import * as anchor from "@coral-xyz/anchor";
import { Program } from "@coral-xyz/anchor";
import { Voting } from "../target/types/voting";
import { expect } from "chai";
import { PublicKey, Keypair, LAMPORTS_PER_SOL } from "@solana/web3.js";

describe("voting", () => {
  const provider = anchor.AnchorProvider.env();
  anchor.setProvider(provider);

  const program = anchor.workspace.Voting as Program<Voting>;
  const admin = provider.wallet;

  // PDAs (for fetching accounts)
  let votingStatePda: PublicKey;
  let vaultPda: PublicKey;

  // Test accounts
  const voter1 = Keypair.generate();
  const voter2 = Keypair.generate();
  const candidate1 = Keypair.generate();
  const candidate2 = Keypair.generate();

  // Helper function to confirm transaction
  async function confirmTx(signature: string) {
    const latestBlockhash = await provider.connection.getLatestBlockhash();
    await provider.connection.confirmTransaction({
      signature,
      blockhash: latestBlockhash.blockhash,
      lastValidBlockHeight: latestBlockhash.lastValidBlockHeight,
    });
  }

  before(async () => {
    // Derive PDAs (needed for fetching accounts later)
    [votingStatePda] = PublicKey.findProgramAddressSync(
      [Buffer.from("voting_state")],
      program.programId
    );

    [vaultPda] = PublicKey.findProgramAddressSync(
      [Buffer.from("vault")],
      program.programId
    );

    // Airdrop SOL to voters
    const airdropTx1 = await provider.connection.requestAirdrop(
      voter1.publicKey,
      10 * LAMPORTS_PER_SOL
    );
    await confirmTx(airdropTx1);

    const airdropTx2 = await provider.connection.requestAirdrop(
      voter2.publicKey,
      10 * LAMPORTS_PER_SOL
    );
    await confirmTx(airdropTx2);
  });

  it("Initializes voting", async () => {
    const now = Math.floor(Date.now() / 1000);
    const startTime = new anchor.BN(now - 60); // Started 1 minute ago
    const endTime = new anchor.BN(now + 3600); // Ends in 1 hour

    // In Anchor 0.31+, PDAs are automatically resolved
    await program.methods
      .initialize(startTime, endTime)
      .accounts({
        admin: admin.publicKey,
      })
      .rpc();

    const votingState = await program.account.votingState.fetch(votingStatePda);
    expect(votingState.admin.toString()).to.equal(admin.publicKey.toString());
    expect(votingState.totalDeposits.toNumber()).to.equal(0);
    expect(votingState.isFinalized).to.equal(false);
  });

  it("Allows voting with SOL deposit", async () => {
    const [candidateVotesPda] = PublicKey.findProgramAddressSync(
      [Buffer.from("candidate"), candidate1.publicKey.toBuffer()],
      program.programId
    );

    const voteAmount = new anchor.BN(1 * LAMPORTS_PER_SOL);

    // In Anchor 0.31+, only non-derivable accounts need to be passed
    await program.methods
      .vote(voteAmount)
      .accounts({
        candidate: candidate1.publicKey,
        voter: voter1.publicKey,
      })
      .signers([voter1])
      .rpc();

    const candidateVotes = await program.account.candidateVotes.fetch(
      candidateVotesPda
    );
    expect(candidateVotes.totalVotes.toNumber()).to.equal(1 * LAMPORTS_PER_SOL);

    const votingState = await program.account.votingState.fetch(votingStatePda);
    expect(votingState.totalDeposits.toNumber()).to.equal(1 * LAMPORTS_PER_SOL);
  });

  it("Allows multiple voters to vote for same candidate", async () => {
    const [candidateVotesPda] = PublicKey.findProgramAddressSync(
      [Buffer.from("candidate"), candidate1.publicKey.toBuffer()],
      program.programId
    );

    const voteAmount = new anchor.BN(2 * LAMPORTS_PER_SOL);

    await program.methods
      .vote(voteAmount)
      .accounts({
        candidate: candidate1.publicKey,
        voter: voter2.publicKey,
      })
      .signers([voter2])
      .rpc();

    const candidateVotes = await program.account.candidateVotes.fetch(
      candidateVotesPda
    );
    expect(candidateVotes.totalVotes.toNumber()).to.equal(3 * LAMPORTS_PER_SOL);
  });

  it("Allows voting for different candidate", async () => {
    const [candidateVotesPda] = PublicKey.findProgramAddressSync(
      [Buffer.from("candidate"), candidate2.publicKey.toBuffer()],
      program.programId
    );

    // Fixed: Use integer division instead of float
    const voteAmount = new anchor.BN(LAMPORTS_PER_SOL / 2);

    await program.methods
      .vote(voteAmount)
      .accounts({
        candidate: candidate2.publicKey,
        voter: voter1.publicKey,
      })
      .signers([voter1])
      .rpc();

    const candidateVotes = await program.account.candidateVotes.fetch(
      candidateVotesPda
    );
    expect(candidateVotes.totalVotes.toNumber()).to.equal(LAMPORTS_PER_SOL / 2);

    const votingState = await program.account.votingState.fetch(votingStatePda);
    expect(votingState.totalDeposits.toNumber()).to.equal(
      3 * LAMPORTS_PER_SOL + LAMPORTS_PER_SOL / 2
    );
  });
});

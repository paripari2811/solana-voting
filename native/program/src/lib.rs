use borsh::{BorshDeserialize, BorshSerialize};
use solana_program::{
    account_info::{next_account_info, AccountInfo},
    entrypoint,
    entrypoint::ProgramResult,
    msg,
    program_error::ProgramError,
    pubkey::Pubkey,
};

// Declare the program entrypoint
entrypoint!(process_instruction);

// Program entrypoint
pub fn process_instruction(
    program_id: &Pubkey,
    instruction_data: &[u8],
) -> ProgramResult {
    msg!("Native Voting Program entrypoint");

    // Parse instruction
    let instruction = VotingInstruction::unpack(instruction_data)?;

    // Route to appropriate handler
    match instruction {
        VotingInstruction::Initialize { start_time, end_time } => {
            msg!("Instruction: Initialize");
            process_initialize(program_id, accounts, start_time, end_time)
        }
        VotingInstruction::Vote { amount } => {
            msg!("Instruction: Vote");
            process_vote(program_id, accounts, amount)
        }
        VotingInstruction::Finalize => {
            msg!("Instruction: Finalize");
            process_finalize(program_id, accounts)
        }
        VotingInstruction::Withdraw => {
            msg!("Instruction: Withdraw");
            process_withdraw(program_id, accounts)
        }
    }
}

// ============================================================================
// Instructions
// ============================================================================

#[derive(BorshSerialize, BorshDeserialize, Debug)]
pub enum VotingInstruction {
    /// Initialize the voting campaign
    /// Accounts expected:
    /// 0. `[writable]` Voting state account (PDA)
    /// 1. `[writable]` Vault account (PDA)
    /// 2. `[signer]` Admin
    /// 3. `[]` System program
    Initialize { start_time: i64, end_time: i64 },

    /// Vote for a candidate
    /// Accounts expected:
    /// 0. `[writable]` Voting state account
    /// 1. `[writable]` Vault account
    /// 2. `[writable]` Candidate votes account (PDA)
    /// 3. `[writable]` Vote record account (PDA)
    /// 4. `[]` Candidate
    /// 5. `[signer, writable]` Voter
    /// 6. `[]` System program
    Vote { amount: u64 },

    /// Finalize the voting
    /// Accounts expected:
    /// 0. `[writable]` Voting state account
    /// 1. `[signer]` Admin
    Finalize,

    /// Withdraw SOL from vault
    /// Accounts expected:
    /// 0. `[]` Voting state account
    /// 1. `[writable]` Vault account
    /// 2. `[signer, writable]` Admin
    Withdraw,
}

impl VotingInstruction {
    pub fn unpack(input: &[u8]) -> Result<Self, ProgramError> {
        let (&variant, rest) = input
            .split_first()
            .ok_or(ProgramError::InvalidInstructionData)?;

        Ok(match variant {
            0 => {
                let payload = InitializePayload::try_from_slice(rest)?;
                Self::Initialize {
                    start_time: payload.start_time,
                    end_time: payload.end_time,
                }
            }
            1 => {
                let payload = VotePayload::try_from_slice(rest)?;
                Self::Vote {
                    amount: payload.amount,
                }
            }
            2 => Self::Finalize,
            3 => Self::Withdraw,
            _ => return Err(ProgramError::InvalidInstructionData),
        })
    }
}

#[derive(BorshDeserialize)]
struct InitializePayload {
    start_time: i64,
    end_time: i64,
}

#[derive(BorshDeserialize)]
struct VotePayload {
    amount: u64,
}

// ============================================================================
// State
// ============================================================================

#[derive(BorshSerialize, BorshDeserialize, Debug, Default)]
pub struct VotingState {
    pub is_initialized: bool,
    pub admin: Pubkey,
    pub start_time: i64,
    pub end_time: i64,
    pub total_deposits: u64,
    pub winner: Pubkey,
    pub winner_votes: u64,
    pub is_finalized: bool,
    pub bump: u8,
}

#[derive(BorshSerialize, BorshDeserialize, Debug, Default)]
pub struct CandidateVotes {
    pub is_initialized: bool,
    pub candidate: Pubkey,
    pub total_votes: u64,
    pub bump: u8,
}

#[derive(BorshSerialize, BorshDeserialize, Debug, Default)]
pub struct VoteRecord {
    pub is_initialized: bool,
    pub voter: Pubkey,
    pub candidate: Pubkey,
    pub amount: u64,
    pub bump: u8,
}

// ============================================================================
// Processor Functions
// ============================================================================

fn process_initialize(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    start_time: i64,
    end_time: i64,
) -> ProgramResult {
    let account_info_iter = &mut accounts.iter();

    let voting_state_info = next_account_info(account_info_iter)?;
    let _vault_info = next_account_info(account_info_iter)?;
    let admin_info = next_account_info(account_info_iter)?;
    let _system_program = next_account_info(account_info_iter)?;

    // Verify admin is signer
    if !admin_info.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }

    // Verify voting_state is owned by this program
    if voting_state_info.owner != program_id {
        return Err(ProgramError::IncorrectProgramId);
    }

    // Validate time range
    if start_time >= end_time {
        msg!("Error: start_time must be before end_time");
        return Err(ProgramError::InvalidArgument);
    }

    // Initialize voting state
    let mut voting_state = VotingState::try_from_slice(&voting_state_info.data.borrow())?;
    voting_state.is_initialized = true;
    voting_state.admin = *admin_info.key;
    voting_state.start_time = start_time;
    voting_state.end_time = end_time;
    voting_state.total_deposits = 0;
    voting_state.is_finalized = false;

    voting_state.serialize(&mut &mut voting_state_info.data.borrow_mut()[..])?;

    msg!("Voting initialized! Start: {}, End: {}", start_time, end_time);
    Ok(())
}

fn process_vote(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    amount: u64,
) -> ProgramResult {
    let account_info_iter = &mut accounts.iter();

    let voting_state_info = next_account_info(account_info_iter)?;
    let vault_info = next_account_info(account_info_iter)?;
    let candidate_votes_info = next_account_info(account_info_iter)?;
    let vote_record_info = next_account_info(account_info_iter)?;
    let candidate_info = next_account_info(account_info_iter)?;
    let voter_info = next_account_info(account_info_iter)?;
    let _system_program = next_account_info(account_info_iter)?;

    // Verify voter is signer
    if !voter_info.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }

    // Verify accounts are owned by this program
    if voting_state_info.owner != program_id {
        return Err(ProgramError::IncorrectProgramId);
    }

    // TODO: Add full implementation
    // - Check voting time
    // - Transfer SOL
    // - Update candidate votes
    // - Update vote record
    // - Update total deposits

    msg!("Vote recorded: {} lamports for candidate {}", amount, candidate_info.key);
    Ok(())
}

fn process_finalize(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
) -> ProgramResult {
    let account_info_iter = &mut accounts.iter();

    let voting_state_info = next_account_info(account_info_iter)?;
    let admin_info = next_account_info(account_info_iter)?;

    // Verify admin is signer
    if !admin_info.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }

    // Verify voting_state is owned by this program
    if voting_state_info.owner != program_id {
        return Err(ProgramError::IncorrectProgramId);
    }

    let mut voting_state = VotingState::try_from_slice(&voting_state_info.data.borrow())?;

    // Verify admin
    if voting_state.admin != *admin_info.key {
        msg!("Error: Only admin can finalize");
        return Err(ProgramError::InvalidAccountData);
    }

    // TODO: Check voting has ended

    voting_state.is_finalized = true;
    voting_state.serialize(&mut &mut voting_state_info.data.borrow_mut()[..])?;

    msg!("Voting finalized!");
    Ok(())
}

fn process_withdraw(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
) -> ProgramResult {
    let account_info_iter = &mut accounts.iter();

    let voting_state_info = next_account_info(account_info_iter)?;
    let vault_info = next_account_info(account_info_iter)?;
    let admin_info = next_account_info(account_info_iter)?;

    // Verify admin is signer
    if !admin_info.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }

    // Verify voting_state is owned by this program
    if voting_state_info.owner != program_id {
        return Err(ProgramError::IncorrectProgramId);
    }

    let voting_state = VotingState::try_from_slice(&voting_state_info.data.borrow())?;

    // Verify admin
    if voting_state.admin != *admin_info.key {
        msg!("Error: Only admin can withdraw");
        return Err(ProgramError::InvalidAccountData);
    }

    // Verify finalized
    if !voting_state.is_finalized {
        msg!("Error: Voting not finalized");
        return Err(ProgramError::InvalidAccountData);
    }

    // TODO: Transfer SOL from vault to admin

    msg!("Withdrawal complete!");
    Ok(())
}

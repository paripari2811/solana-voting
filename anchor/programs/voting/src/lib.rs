use anchor_lang::prelude::*;
use anchor_lang::system_program;

declare_id!("Fg6PaFpoGXkYsidMpWTK6W2BeZ7FEfcYkg476zPFsLnS");

#[program]
pub mod voting {
    use super::*;

    /// Initialize the voting campaign with start and end times
    pub fn initialize(ctx: Context<Initialize>, start_time: i64, end_time: i64) -> Result<()> {
        require!(start_time < end_time, VotingError::InvalidTimeRange);

        let voting_state = &mut ctx.accounts.voting_state;
        voting_state.admin = ctx.accounts.admin.key();
        voting_state.start_time = start_time;
        voting_state.end_time = end_time;
        voting_state.total_deposits = 0;
        voting_state.winner = Pubkey::default();
        voting_state.winner_votes = 0;
        voting_state.is_finalized = false;
        voting_state.bump = ctx.bumps.voting_state;

        msg!("Voting initialized! Start: {}, End: {}", start_time, end_time);
        Ok(())
    }

    /// Vote for a candidate by depositing SOL
    pub fn vote(ctx: Context<CastVote>, amount: u64) -> Result<()> {
        require!(amount > 0, VotingError::ZeroAmount);

        let clock = Clock::get()?;
        let voting_state = &ctx.accounts.voting_state;

        // Check voting is active
        require!(
            clock.unix_timestamp >= voting_state.start_time,
            VotingError::VotingNotStartedroma
        );
        require!(
            clock.unix_timestamp <= voting_state.end_time,
            VotingError::VotingEnded
        );

        // Transfer SOL from voter to vault
        let cpi_context = CpiContext::new(
            ctx.accounts.system_program.to_account_info(),
            system_program::Transfer {
                from: ctx.accounts.voter.to_account_info(),
                to: ctx.accounts.vault.to_account_info(),
            },
        );
        system_program::transfer(cpi_context, amount)?;

        // Update candidate votes
        let candidate_votes = &mut ctx.accounts.candidate_votes;
        if candidate_votes.candidate == Pubkey::default() {
            candidate_votes.candidate = ctx.accounts.candidate.key();
            candidate_votes.total_votes = 0;
            candidate_votes.bump = ctx.bumps.candidate_votes;
        }
        candidate_votes.total_votes = candidate_votes
            .total_votes
            .checked_add(amount)
            .ok_or(VotingError::Overflow)?;

        // Update vote record
        let vote_record = &mut ctx.accounts.vote_record;
        if vote_record.voter == Pubkey::default() {
            vote_record.voter = ctx.accounts.voter.key();
            vote_record.candidate = ctx.accounts.candidate.key();
            vote_record.amount = 0;
            vote_record.bump = ctx.bumps.vote_record;
        }
        vote_record.amount = vote_record
            .amount
            .checked_add(amount)
            .ok_or(VotingError::Overflow)?;

        // Update total deposits
        let voting_state = &mut ctx.accounts.voting_state;
        voting_state.total_deposits = voting_state
            .total_deposits
            .checked_add(amount)
            .ok_or(VotingError::Overflow)?;

        msg!(
            "Vote recorded: {} lamports for candidate {}",
            amount,
            ctx.accounts.candidate.key()
        );
        Ok(())
    }

    /// Submit a candidate's vote count for winner determination
    /// Admin calls this for each candidate, and the contract tracks the highest
    pub fn submit_candidate(ctx: Context<SubmitCandidate>) -> Result<()> {
        let clock = Clock::get()?;
        let voting_state = &mut ctx.accounts.voting_state;

        // Only admin can submit candidates
        require!(
            ctx.accounts.admin.key() == voting_state.admin,
            VotingError::Unauthorized
        );

        // Voting must have ended
        require!(
            clock.unix_timestamp > voting_state.end_time,
            VotingError::VotingNotEnded
        );

        // Cannot submit after finalization
        require!(!voting_state.is_finalized, VotingError::AlreadyFinalized);

        let candidate_votes = &ctx.accounts.candidate_votes;

        // Update winner if this candidate has more votes
        if candidate_votes.total_votes > voting_state.winner_votes {
            voting_state.winner = candidate_votes.candidate;
            voting_state.winner_votes = candidate_votes.total_votes;
            msg!(
                "New leading candidate: {} with {} votes",
                candidate_votes.candidate,
                candidate_votes.total_votes
            );
        }

        Ok(())
    }

    /// Finalize the voting - locks in the winner
    pub fn finalize(ctx: Context<Finalize>) -> Result<()> {
        let clock = Clock::get()?;
        let voting_state = &mut ctx.accounts.voting_state;

        // Only admin can finalize
        require!(
            ctx.accounts.admin.key() == voting_state.admin,
            VotingError::Unauthorized
        );

        // Voting must have ended
        require!(
            clock.unix_timestamp > voting_state.end_time,
            VotingError::VotingNotEnded
        );

        // Cannot finalize twice
        require!(!voting_state.is_finalized, VotingError::AlreadyFinalized);

        voting_state.is_finalized = true;

        msg!("Voting finalized! Winner: {} with {} votes",
            voting_state.winner,
            voting_state.winner_votes
        );
        Ok(())
    }

    /// Admin withdraws all deposited SOL after finalization
    pub fn withdraw(ctx: Context<Withdraw>) -> Result<()> {
        let voting_state = &ctx.accounts.voting_state;

        // Only admin can withdraw
        require!(
            ctx.accounts.admin.key() == voting_state.admin,
            VotingError::Unauthorized
        );

        // Must be finalized
        require!(voting_state.is_finalized, VotingError::NotFinalized);

        // Get vault balance (excluding rent)
        let vault = &ctx.accounts.vault;
        let rent = Rent::get()?;
        let vault_balance = vault.lamports();
        let rent_exempt = rent.minimum_balance(0);

        let withdraw_amount = vault_balance.saturating_sub(rent_exempt);
        require!(withdraw_amount > 0, VotingError::NothingToWithdraw);

        // Transfer from vault to admin
        **vault.to_account_info().try_borrow_mut_lamports()? -= withdraw_amount;
        **ctx.accounts.admin.to_account_info().try_borrow_mut_lamports()? += withdraw_amount;
        Ok(())
    }
}

// ============================================================================
// Account Structures
// ============================================================================

#[account]
#[derive(InitSpace)]
pub struct VotingState {
    pub admin: Pubkey,        // Admin who controls the voting
    pub start_time: i64,      // Unix timestamp for voting start
    pub end_time: i64,        // Unix timestamp for voting end
    pub total_deposits: u64,  // Total SOL deposited (in lamports)
    pub winner: Pubkey,       // Winner address (set during finalization)
    pub winner_votes: u64,    // Winner's vote count
    pub is_finalized: bool,   // Whether voting has been finalized
    pub bump: u8,             // PDA bump
}

#[account]
#[derive(InitSpace)]
pub struct CandidateVotes {
    pub candidate: Pubkey,    // The candidate address
    pub total_votes: u64,     // Total lamports voted for this candidate
    pub bump: u8,             // PDA bump
}

#[account]
#[derive(InitSpace)]
pub struct VoteRecord {
    pub voter: Pubkey,        // The voter's address
    pub candidate: Pubkey,    // Who they voted for
    pub amount: u64,          // Amount deposited (in lamports)
    pub bump: u8,             // PDA bump
}

// ============================================================================
// Instruction Contexts
// ============================================================================

#[derive(Accounts)]
pub struct Initialize<'info> {
    #[account(
        init,
        payer = admin,
        space = 8 + VotingState::INIT_SPACE,
        seeds = [b"voting_state"],
        bump
    )]
    pub voting_state: Account<'info, VotingState>,

    /// CHECK: This is the vault PDA that holds deposited SOL
    #[account(
        init,
        payer = admin,
        space = 0,
        seeds = [b"vault"],
        bump
    )]
    pub vault: AccountInfo<'info>,

    #[account(mut)]
    pub admin: Signer<'info>,

    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct CastVote<'info> {
    #[account(
        mut,
        seeds = [b"voting_state"],
        bump = voting_state.bump
    )]
    pub voting_state: Account<'info, VotingState>,

    /// CHECK: This is the vault PDA that holds deposited SOL
    #[account(
        mut,
        seeds = [b"vault"],
        bump
    )]
    pub vault: AccountInfo<'info>,

    #[account(
        init_if_needed,
        payer = voter,
        space = 8 + CandidateVotes::INIT_SPACE,
        seeds = [b"candidate", candidate.key().as_ref()],
        bump
    )]
    pub candidate_votes: Account<'info, CandidateVotes>,

    #[account(
        init_if_needed,
        payer = voter,
        space = 8 + VoteRecord::INIT_SPACE,
        seeds = [b"vote_record", voter.key().as_ref(), candidate.key().as_ref()],
        bump
    )]
    pub vote_record: Account<'info, VoteRecord>,

    /// CHECK: This is the candidate being voted for (any address)
    pub candidate: AccountInfo<'info>,

    #[account(mut)]
    pub voter: Signer<'info>,

    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct SubmitCandidate<'info> {
    #[account(
        mut,
        seeds = [b"voting_state"],
        bump = voting_state.bump
    )]
    pub voting_state: Account<'info, VotingState>,

    #[account(
        seeds = [b"candidate", candidate_votes.candidate.as_ref()],
        bump = candidate_votes.bump
    )]
    pub candidate_votes: Account<'info, CandidateVotes>,

    #[account(mut)]
    pub admin: Signer<'info>,
}

#[derive(Accounts)]
pub struct Finalize<'info> {
    #[account(
        mut,
        seeds = [b"voting_state"],
        bump = voting_state.bump
    )]
    pub voting_state: Account<'info, VotingState>,

    #[account(mut)]
    pub admin: Signer<'info>,
}

#[derive(Accounts)]
pub struct Withdraw<'info> {
    #[account(
        seeds = [b"voting_state"],
        bump = voting_state.bump
    )]
    pub voting_state: Account<'info, VotingState>,

    /// CHECK: This is the vault PDA that holds deposited SOL
    #[account(
        mut,
        seeds = [b"vault"],
        bump
    )]
    pub vault: AccountInfo<'info>,

    #[account(mut)]
    pub admin: Signer<'info>,
}

// ============================================================================
// Errors
// ============================================================================

#[error_code]
pub enum VotingError {
    #[msg("End time must be after start time")]
    InvalidTimeRange,
    #[msg("Voting has not started yet")]
    VotingNotStarted,
    #[msg("Voting has already ended")]
    VotingEnded,
    #[msg("Voting has not ended yet")]
    VotingNotEnded,
    #[msg("Voting already finalized")]
    AlreadyFinalized,
    #[msg("Voting not finalized yet")]
    NotFinalized,
    #[msg("Unauthorized action")]
    Unauthorized,
    #[msg("Amount must be greater than zero")]
    ZeroAmount,
    #[msg("Arithmetic overflow")]
    Overflow,
    #[msg("Nothing to withdraw")]
    NothingToWithdraw,
}

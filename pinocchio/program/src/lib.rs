use pinocchio::{
    account_info::AccountInfo,
    entrypoint,
    msg,
    program_error::ProgramError,
    pubkey::Pubkey,
    ProgramResult,
    sysvars::{clock::Clock, rent::Rent, Sysvar},
};
use pinocchio_system::instructions::Transfer;

// Declare program entrypoint
entrypoint!(process_instruction);

// Program ID (replace with your actual program ID)
pinocchio::declare_id!("Vote111111111111111111111111111111111111111");

// ============================================================================
// Constants
// ============================================================================

pub const VOTING_STATE_SEED: &[u8] = b"voting_state";
pub const VAULT_SEED: &[u8] = b"vault";
pub const CANDIDATE_SEED: &[u8] = b"candidate";
pub const VOTE_RECORD_SEED: &[u8] = b"vote_record";

// Account sizes
pub const VOTING_STATE_SIZE: usize = 1 + 32 + 8 + 8 + 8 + 32 + 8 + 1 + 1; // 99 bytes
pub const CANDIDATE_VOTES_SIZE: usize = 1 + 32 + 8 + 1; // 42 bytes
pub const VOTE_RECORD_SIZE: usize = 1 + 32 + 32 + 8 + 1; // 74 bytes

// ============================================================================
// Instruction Enum
// ============================================================================

#[repr(u8)]
pub enum VotingInstruction {
    /// Initialize voting campaign
    /// Accounts:
    /// 0. [writable] Voting state PDA
    /// 1. [writable] Vault PDA
    /// 2. [signer] Admin
    /// 3. [] System Program
    Initialize = 0,

    /// Cast a vote
    /// Accounts:
    /// 0. [writable] Voting state PDA
    /// 1. [writable] Vault PDA
    /// 2. [writable] Candidate votes PDA
    /// 3. [writable] Vote record PDA
    /// 4. [] Candidate
    /// 5. [signer, writable] Voter
    /// 6. [] System Program
    Vote = 1,

    /// Finalize voting
    /// Accounts:
    /// 0. [writable] Voting state PDA
    /// 1. [signer] Admin
    Finalize = 2,

    /// Withdraw funds
    /// Accounts:
    /// 0. [] Voting state PDA
    /// 1. [writable] Vault PDA
    /// 2. [signer, writable] Admin
    Withdraw = 3,
}

// ============================================================================
// State Structures (Zero-Copy Layout)
// ============================================================================

/// VotingState - stored on-chain
/// Layout: is_initialized (1) + admin (32) + start_time (8) + end_time (8) +
///         total_deposits (8) + winner (32) + winner_votes (8) + is_finalized (1) + bump (1)
#[repr(C)]
pub struct VotingState {
    pub is_initialized: u8,
    pub admin: [u8; 32],
    pub start_time: i64,
    pub end_time: i64,
    pub total_deposits: u64,
    pub winner: [u8; 32],
    pub winner_votes: u64,
    pub is_finalized: u8,
    pub bump: u8,
}

/// CandidateVotes - stored on-chain
#[repr(C)]
pub struct CandidateVotes {
    pub is_initialized: u8,
    pub candidate: [u8; 32],
    pub total_votes: u64,
    pub bump: u8,
}

/// VoteRecord - stored on-chain
#[repr(C)]
pub struct VoteRecord {
    pub is_initialized: u8,
    pub voter: [u8; 32],
    pub candidate: [u8; 32],
    pub amount: u64,
    pub bump: u8,
}

// ============================================================================
// Entrypoint
// ============================================================================

pub fn process_instruction(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    instruction_data: &[u8],
) -> ProgramResult {
    // Parse instruction
    let (instruction, data) = instruction_data
        .split_first()
        .ok_or(ProgramError::InvalidInstructionData)?;

    match *instruction {
        0 => {
            msg!("Instruction: Initialize");
            process_initialize(program_id, accounts, data)
        }
        1 => {
            msg!("Instruction: Vote");
            process_vote(program_id, accounts, data)
        }
        2 => {
            msg!("Instruction: Finalize");
            process_finalize(program_id, accounts)
        }
        3 => {
            msg!("Instruction: Withdraw");
            process_withdraw(program_id, accounts)
        }
        _ => Err(ProgramError::InvalidInstructionData),
    }
}

// ============================================================================
// Initialize Instruction
// ============================================================================

fn process_initialize(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    data: &[u8],
) -> ProgramResult {
    // Parse accounts
    let [voting_state_info, vault_info, admin_info, system_program] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };

    // Verify admin is signer
    if !admin_info.is_signer() {
        return Err(ProgramError::MissingRequiredSignature);
    }

    // Parse instruction data (start_time: i64, end_time: i64)
    if data.len() < 16 {
        return Err(ProgramError::InvalidInstructionData);
    }
    let start_time = i64::from_le_bytes(data[0..8].try_into().unwrap());
    let end_time = i64::from_le_bytes(data[8..16].try_into().unwrap());

    // Validate time range
    if start_time >= end_time {
        msg!("Error: start_time must be before end_time");
        return Err(ProgramError::InvalidArgument);
    }

    // Derive voting state PDA
    let (voting_state_pda, voting_bump) =
        Pubkey::find_program_address(&[VOTING_STATE_SEED], program_id);
    if voting_state_info.key() != &voting_state_pda {
        msg!("Error: Invalid voting state PDA");
        return Err(ProgramError::InvalidAccountData);
    }

    // Derive vault PDA
    let (vault_pda, _vault_bump) = Pubkey::find_program_address(&[VAULT_SEED], program_id);
    if vault_info.key() != &vault_pda {
        msg!("Error: Invalid vault PDA");
        return Err(ProgramError::InvalidAccountData);
    }

    // Initialize voting state (zero-copy write)
    let voting_state_data = unsafe { voting_state_info.borrow_mut_data_unchecked() };

    // Write fields directly to account data
    voting_state_data[0] = 1; // is_initialized = true
    voting_state_data[1..33].copy_from_slice(admin_info.key().as_ref()); // admin
    voting_state_data[33..41].copy_from_slice(&start_time.to_le_bytes()); // start_time
    voting_state_data[41..49].copy_from_slice(&end_time.to_le_bytes()); // end_time
    voting_state_data[49..57].copy_from_slice(&0u64.to_le_bytes()); // total_deposits
    voting_state_data[57..89].copy_from_slice(&[0u8; 32]); // winner (empty)
    voting_state_data[89..97].copy_from_slice(&0u64.to_le_bytes()); // winner_votes
    voting_state_data[97] = 0; // is_finalized = false
    voting_state_data[98] = voting_bump; // bump

    msg!("Voting initialized! Start: {}, End: {}", start_time, end_time);
    Ok(())
}

// ============================================================================
// Vote Instruction
// ============================================================================

fn process_vote(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    data: &[u8],
) -> ProgramResult {
    // Parse accounts
    let [voting_state_info, vault_info, candidate_votes_info, vote_record_info, candidate_info, voter_info, system_program] =
        accounts
    else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };

    // Verify voter is signer
    if !voter_info.is_signer() {
        return Err(ProgramError::MissingRequiredSignature);
    }

    // Parse amount
    if data.len() < 8 {
        return Err(ProgramError::InvalidInstructionData);
    }
    let amount = u64::from_le_bytes(data[0..8].try_into().unwrap());

    if amount == 0 {
        msg!("Error: Amount must be greater than zero");
        return Err(ProgramError::InvalidArgument);
    }

    // Read voting state (zero-copy)
    let voting_state_data = unsafe { voting_state_info.borrow_data_unchecked() };
    let start_time = i64::from_le_bytes(voting_state_data[33..41].try_into().unwrap());
    let end_time = i64::from_le_bytes(voting_state_data[41..49].try_into().unwrap());
    let total_deposits = u64::from_le_bytes(voting_state_data[49..57].try_into().unwrap());

    // Check voting is active
    let clock = Clock::get()?;
    if clock.unix_timestamp < start_time {
        msg!("Error: Voting has not started");
        return Err(ProgramError::InvalidArgument);
    }
    if clock.unix_timestamp > end_time {
        msg!("Error: Voting has ended");
        return Err(ProgramError::InvalidArgument);
    }

    // Transfer SOL from voter to vault
    Transfer {
        from: voter_info,
        to: vault_info,
    }
    .invoke(amount)?;

    // Update candidate votes (zero-copy)
    let candidate_votes_data = unsafe { candidate_votes_info.borrow_mut_data_unchecked() };
    let is_initialized = candidate_votes_data[0];

    if is_initialized == 0 {
        // Initialize new candidate votes account
        candidate_votes_data[0] = 1; // is_initialized
        candidate_votes_data[1..33].copy_from_slice(candidate_info.key().as_ref());
        candidate_votes_data[33..41].copy_from_slice(&amount.to_le_bytes());
    } else {
        // Update existing votes
        let current_votes = u64::from_le_bytes(candidate_votes_data[33..41].try_into().unwrap());
        let new_votes = current_votes.checked_add(amount).ok_or(ProgramError::ArithmeticOverflow)?;
        candidate_votes_data[33..41].copy_from_slice(&new_votes.to_le_bytes());
    }

    // Update vote record (zero-copy)
    let vote_record_data = unsafe { vote_record_info.borrow_mut_data_unchecked() };
    let is_record_initialized = vote_record_data[0];

    if is_record_initialized == 0 {
        // Initialize new vote record
        vote_record_data[0] = 1; // is_initialized
        vote_record_data[1..33].copy_from_slice(voter_info.key().as_ref());
        vote_record_data[33..65].copy_from_slice(candidate_info.key().as_ref());
        vote_record_data[65..73].copy_from_slice(&amount.to_le_bytes());
    } else {
        // Update existing record
        let current_amount = u64::from_le_bytes(vote_record_data[65..73].try_into().unwrap());
        let new_amount = current_amount.checked_add(amount).ok_or(ProgramError::ArithmeticOverflow)?;
        vote_record_data[65..73].copy_from_slice(&new_amount.to_le_bytes());
    }

    // Update total deposits in voting state
    let voting_state_data = unsafe { voting_state_info.borrow_mut_data_unchecked() };
    let new_total = total_deposits.checked_add(amount).ok_or(ProgramError::ArithmeticOverflow)?;
    voting_state_data[49..57].copy_from_slice(&new_total.to_le_bytes());

    msg!("Vote recorded: {} lamports for candidate", amount);
    Ok(())
}

// ============================================================================
// Finalize Instruction
// ============================================================================

fn process_finalize(program_id: &Pubkey, accounts: &[AccountInfo]) -> ProgramResult {
    // Parse accounts
    let [voting_state_info, admin_info] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };

    // Verify admin is signer
    if !admin_info.is_signer() {
        return Err(ProgramError::MissingRequiredSignature);
    }

    // Verify voting state ownership
    if voting_state_info.owner() != program_id {
        return Err(ProgramError::IncorrectProgramId);
    }

    // Read and validate admin
    let voting_state_data = unsafe { voting_state_info.borrow_data_unchecked() };
    let stored_admin = &voting_state_data[1..33];
    if stored_admin != admin_info.key().as_ref() {
        msg!("Error: Only admin can finalize");
        return Err(ProgramError::InvalidAccountData);
    }

    // Check voting has ended
    let end_time = i64::from_le_bytes(voting_state_data[41..49].try_into().unwrap());
    let clock = Clock::get()?;
    if clock.unix_timestamp <= end_time {
        msg!("Error: Voting has not ended");
        return Err(ProgramError::InvalidArgument);
    }

    // Check not already finalized
    let is_finalized = voting_state_data[97];
    if is_finalized == 1 {
        msg!("Error: Already finalized");
        return Err(ProgramError::InvalidAccountData);
    }

    // Set finalized flag
    let voting_state_data = unsafe { voting_state_info.borrow_mut_data_unchecked() };
    voting_state_data[97] = 1;

    msg!("Voting finalized!");
    Ok(())
}

// ============================================================================
// Withdraw Instruction
// ============================================================================

fn process_withdraw(program_id: &Pubkey, accounts: &[AccountInfo]) -> ProgramResult {
    // Parse accounts
    let [voting_state_info, vault_info, admin_info] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };

    // Verify admin is signer
    if !admin_info.is_signer() {
        return Err(ProgramError::MissingRequiredSignature);
    }

    // Read voting state
    let voting_state_data = unsafe { voting_state_info.borrow_data_unchecked() };

    // Verify admin
    let stored_admin = &voting_state_data[1..33];
    if stored_admin != admin_info.key().as_ref() {
        msg!("Error: Only admin can withdraw");
        return Err(ProgramError::InvalidAccountData);
    }

    // Check is finalized
    let is_finalized = voting_state_data[97];
    if is_finalized != 1 {
        msg!("Error: Voting not finalized");
        return Err(ProgramError::InvalidAccountData);
    }

    // Calculate withdraw amount (leave minimum for rent)
    let rent = Rent::get()?;
    let vault_balance = vault_info.lamports();
    let rent_exempt = rent.minimum_balance(0);
    let withdraw_amount = vault_balance.saturating_sub(rent_exempt);

    if withdraw_amount == 0 {
        msg!("Error: Nothing to withdraw");
        return Err(ProgramError::InvalidArgument);
    }

    // Transfer SOL from vault to admin (using direct lamport manipulation for PDA)
    unsafe {
        *vault_info.borrow_mut_lamports_unchecked() -= withdraw_amount;
        *admin_info.borrow_mut_lamports_unchecked() += withdraw_amount;
    }

    msg!("Withdrawn {} lamports to admin", withdraw_amount);
    Ok(())
}

// ============================================================================
// Helper Functions
// ============================================================================

/// Derive voting state PDA
pub fn get_voting_state_pda(program_id: &Pubkey) -> (Pubkey, u8) {
    Pubkey::find_program_address(&[VOTING_STATE_SEED], program_id)
}

/// Derive vault PDA
pub fn get_vault_pda(program_id: &Pubkey) -> (Pubkey, u8) {
    Pubkey::find_program_address(&[VAULT_SEED], program_id)
}

/// Derive candidate votes PDA
pub fn get_candidate_votes_pda(program_id: &Pubkey, candidate: &Pubkey) -> (Pubkey, u8) {
    Pubkey::find_program_address(&[CANDIDATE_SEED, candidate.as_ref()], program_id)
}

/// Derive vote record PDA
pub fn get_vote_record_pda(
    program_id: &Pubkey,
    voter: &Pubkey,
    candidate: &Pubkey,
) -> (Pubkey, u8) {
    Pubkey::find_program_address(
        &[VOTE_RECORD_SEED, voter.as_ref(), candidate.as_ref()],
        program_id,
    )
}

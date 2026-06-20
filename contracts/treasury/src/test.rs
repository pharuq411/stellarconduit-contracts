//! # Treasury — Integration Test Suite
//!
//! Unit and integration tests for the Protocol Treasury contract.

extern crate std;

use soroban_sdk::{
    testutils::{Address as _, Events as _},
    Address, Env, String, Vec,
};

// The contract-under-test.
use crate::{
    storage,
    types::{AdminCouncil, SpendingProgram},
    TreasuryContract, TreasuryContractClient,
};

use soroban_sdk::token::StellarAssetClient;

fn create_token_contract<'a>(env: &Env, admin: &Address) -> (StellarAssetClient<'a>, Address) {
    let contract_id = env
        .register_stellar_asset_contract_v2(admin.clone())
        .address();
    (StellarAssetClient::new(env, &contract_id), contract_id)
}

fn create_treasury_contract<'a>(env: &Env) -> TreasuryContractClient<'a> {
    let contract_id = env.register(TreasuryContract, ());
    TreasuryContractClient::new(env, &contract_id)
}

/// Helper: read the treasury balance from inside the contract's storage context.
fn balance_of(env: &Env, contract: &Address) -> i128 {
    env.as_contract(contract, || storage::get_balance(env))
}

/// Helper: set up a treasury client with an admin council of one member.
/// Returns (client, admin_address).
fn setup_with_council<'a>(env: &'a Env) -> (TreasuryContractClient<'a>, Address) {
    let client = create_treasury_contract(env);
    let admin = Address::generate(env);

    let mut members = Vec::new(env);
    members.push_back(admin.clone());
    let council = AdminCouncil {
        members,
        threshold: 1,
    };

    env.as_contract(&client.address, || {
        storage::set_admin_council(env, &council);
    });

    (client, admin)
}

/// Helper: set up a treasury client with an admin council and a token contract.
/// Returns (client, admin_address, token_address, token_client).
fn setup_with_council_and_token<'a>(
    env: &'a Env,
) -> (TreasuryContractClient<'a>, Address, Address, StellarAssetClient<'a>) {
    let (client, admin) = setup_with_council(env);
    let token_owner = Address::generate(env);
    let (token_client, token_address) = create_token_contract(env, &token_owner);

    env.as_contract(&client.address, || {
        storage::set_token_address(env, &token_address);
    });

    (client, admin, token_address, token_client)
}

#[test]
fn test_deposit_increases_balance() {
    let env = Env::default();
    env.mock_all_auths();
    let client = create_treasury_contract(&env);
    let from = Address::generate(&env);

    let (token_client, token_address) = create_token_contract(&env, &from);
    token_client.mint(&from, &10000);

    env.as_contract(&client.address, || {
        storage::set_token_address(&env, &token_address);
    });
    assert_eq!(balance_of(&env, &client.address), 0);

    client.deposit(&from, &1000);
    assert_eq!(balance_of(&env, &client.address), 1000);

    let token_balance =
        soroban_sdk::token::Client::new(&env, &token_address).balance(&client.address);
    assert_eq!(token_balance, 1000);
}

#[test]
fn test_deposit_logs_entry_and_emits_event() {
    let env = Env::default();
    env.mock_all_auths();
    let client = create_treasury_contract(&env);
    let from = Address::generate(&env);
    let (token_client, token_address) = create_token_contract(&env, &from);
    token_client.mint(&from, &10000);

    env.as_contract(&client.address, || {
        storage::set_token_address(&env, &token_address);
    });

    client.deposit(&from, &500);

    // Note: the token transfer also emits an event. The treasury logic emits the SECOND event.
    let events = env.events().all();
    assert_eq!(events.len(), 2);
    let (emitting_contract, _topics, _data) = events.get(1).unwrap();
    assert_eq!(emitting_contract, client.address);
}

#[test]
fn test_deposit_zero_amount() {
    let env = Env::default();
    env.mock_all_auths();
    let client = create_treasury_contract(&env);
    let from = Address::generate(&env);
    let res = client.try_deposit(&from, &0);
    assert_eq!(res, Err(Ok(crate::errors::ContractError::InvalidAmount)));
}

#[test]
fn test_withdraw_by_admin() {
    let env = Env::default();
    env.mock_all_auths();
    let client = create_treasury_contract(&env);
    let admin = Address::generate(&env);
    let to = Address::generate(&env);

    let (token_client, token_address) = create_token_contract(&env, &admin);
    token_client.mint(&admin, &10000);

    env.as_contract(&client.address, || {
        let mut members = soroban_sdk::Vec::new(&env);
        members.push_back(admin.clone());
        let council = crate::types::AdminCouncil {
            members,
            threshold: 1,
        };
        storage::set_admin_council(&env, &council);
        storage::set_token_address(&env, &token_address);
    });
    client.deposit(&admin, &5000);

    client.withdraw(&to, &1000, &String::from_str(&env, "test"));
    assert_eq!(balance_of(&env, &client.address), 4000);

    let token_balance = soroban_sdk::token::Client::new(&env, &token_address).balance(&to);
    assert_eq!(token_balance, 1000);
}

#[test]
#[should_panic]
fn test_withdraw_unauthorized() {
    let env = Env::default();
    // Deliberately no mock_all_auths — admin.require_auth() inside withdraw will panic.
    let client = create_treasury_contract(&env);
    let admin = Address::generate(&env);
    let to = Address::generate(&env);
    let (_, token_address) = create_token_contract(&env, &admin);
    env.as_contract(&client.address, || {
        let mut members = soroban_sdk::Vec::new(&env);
        members.push_back(admin.clone());
        let council = crate::types::AdminCouncil {
            members,
            threshold: 1,
        };
        storage::set_admin_council(&env, &council);
        storage::set_token_address(&env, &token_address);
    });
    client.withdraw(&to, &1000, &String::from_str(&env, "test"));
}

#[test]
fn test_withdraw_insufficient_balance() {
    let env = Env::default();
    env.mock_all_auths();
    let client = create_treasury_contract(&env);
    let admin = Address::generate(&env);
    let to = Address::generate(&env);

    let (token_client, token_address) = create_token_contract(&env, &admin);
    token_client.mint(&admin, &10000);

    env.as_contract(&client.address, || {
        let mut members = soroban_sdk::Vec::new(&env);
        members.push_back(admin.clone());
        let council = crate::types::AdminCouncil {
            members,
            threshold: 1,
        };
        storage::set_admin_council(&env, &council);
        storage::set_token_address(&env, &token_address);
    });
    client.deposit(&admin, &100);

    let res = client.try_withdraw(&to, &200, &String::from_str(&env, "test"));
    assert_eq!(
        res,
        Err(Ok(crate::errors::ContractError::InsufficientBalance))
    );
}

#[test]
fn test_allocate_by_admin() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _admin, _token_address, token_client) = setup_with_council_and_token(&env);
    let depositor = Address::generate(&env);
    token_client.mint(&depositor, &20000);
    client.deposit(&depositor, &10000);

    // Use the public create_program function instead of writing to storage directly
    let program_id = client.create_program(&String::from_str(&env, "Test Program"), &5000);
    client.allocate(&program_id, &2000);

    let (spent, bal) = env.as_contract(&client.address, || {
        let prog = storage::get_spending_program(&env, program_id).unwrap();
        (prog.spent, storage::get_balance(&env))
    });
    assert_eq!(spent, 2000);
    assert_eq!(bal, 8000);
}

#[test]
fn test_allocate_program_not_found() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _admin, _token_address, token_client) = setup_with_council_and_token(&env);
    let depositor = Address::generate(&env);
    token_client.mint(&depositor, &20000);
    client.deposit(&depositor, &10000);

    let res = client.try_allocate(&99, &1000);
    assert_eq!(res, Err(Ok(crate::errors::ContractError::ProgramNotFound)));
}

#[test]
fn test_allocate_program_inactive() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _admin, _token_address, token_client) = setup_with_council_and_token(&env);
    let depositor = Address::generate(&env);
    token_client.mint(&depositor, &20000);
    client.deposit(&depositor, &10000);

    // Create a program via the public API and then deactivate it
    let program_id =
        client.create_program(&String::from_str(&env, "Test Program"), &5000);
    client.deactivate_program(&program_id);

    let res = client.try_allocate(&program_id, &1000);
    assert_eq!(res, Err(Ok(crate::errors::ContractError::ProgramInactive)));
}

#[test]
fn test_allocate_over_budget() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _admin, _token_address, token_client) = setup_with_council_and_token(&env);
    let depositor = Address::generate(&env);
    token_client.mint(&depositor, &20000);
    client.deposit(&depositor, &10000);

    // Create a program with budget 5000, partially spend 4000, then try to exceed budget
    let program_id =
        client.create_program(&String::from_str(&env, "Test Program"), &5000);
    client.allocate(&program_id, &4000);

    let res = client.try_allocate(&program_id, &1500);
    assert_eq!(
        res,
        Err(Ok(crate::errors::ContractError::ProgramOverBudget))
    );
}

#[test]
fn test_allocate_insufficient_treasury_balance() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _admin, _token_address, token_client) = setup_with_council_and_token(&env);
    let depositor = Address::generate(&env);
    token_client.mint(&depositor, &20000);
    client.deposit(&depositor, &3000); // Not enough for the allocation

    let program_id =
        client.create_program(&String::from_str(&env, "Test Program"), &8000);

    let res = client.try_allocate(&program_id, &5000);
    assert_eq!(
        res,
        Err(Ok(crate::errors::ContractError::InsufficientBalance))
    );
}

#[test]
fn test_get_treasury_stats_default() {
    let env = Env::default();
    env.mock_all_auths();
    let client = create_treasury_contract(&env);

    // Before any operations, stats should be all zeros
    let stats = client.get_treasury_stats();
    assert_eq!(stats.current_balance, 0);
    assert_eq!(stats.lifetime_deposited, 0);
    assert_eq!(stats.lifetime_withdrawn, 0);
    assert_eq!(stats.lifetime_allocated, 0);
}

#[test]
fn test_get_treasury_stats_after_deposit() {
    let env = Env::default();
    env.mock_all_auths();
    let client = create_treasury_contract(&env);
    let from = Address::generate(&env);

    let (token_client, token_address) = create_token_contract(&env, &from);
    token_client.mint(&from, &10000);

    env.as_contract(&client.address, || {
        storage::set_token_address(&env, &token_address);
    });

    client.deposit(&from, &1000);
    let stats = client.get_treasury_stats();
    assert_eq!(stats.current_balance, 1000);
    assert_eq!(stats.lifetime_deposited, 1000);
    assert_eq!(stats.lifetime_withdrawn, 0);
    assert_eq!(stats.lifetime_allocated, 0);

    // Second deposit
    client.deposit(&from, &2000);
    let stats = client.get_treasury_stats();
    assert_eq!(stats.current_balance, 3000);
    assert_eq!(stats.lifetime_deposited, 3000);
}

#[test]
fn test_get_treasury_stats_after_withdraw() {
    let env = Env::default();
    env.mock_all_auths();
    let client = create_treasury_contract(&env);
    let admin = Address::generate(&env);
    let to = Address::generate(&env);

    let (token_client, token_address) = create_token_contract(&env, &admin);
    token_client.mint(&admin, &10000);

    env.as_contract(&client.address, || {
        let mut members = soroban_sdk::Vec::new(&env);
        members.push_back(admin.clone());
        let council = crate::types::AdminCouncil {
            members,
            threshold: 1,
        };
        storage::set_admin_council(&env, &council);
        storage::set_token_address(&env, &token_address);
    });

    client.deposit(&admin, &5000);
    client.withdraw(&to, &1500, &String::from_str(&env, "test withdraw"));

    let stats = client.get_treasury_stats();
    assert_eq!(stats.current_balance, 3500);
    assert_eq!(stats.lifetime_deposited, 5000);
    assert_eq!(stats.lifetime_withdrawn, 1500);
    assert_eq!(stats.lifetime_allocated, 0);
}

#[test]
fn test_get_treasury_stats_after_allocate() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _admin, _token_address, token_client) = setup_with_council_and_token(&env);
    let depositor = Address::generate(&env);
    token_client.mint(&depositor, &20000);
    client.deposit(&depositor, &10000);

    let program_id =
        client.create_program(&String::from_str(&env, "Test Program"), &5000);
    client.allocate(&program_id, &2000);

    let stats = client.get_treasury_stats();
    assert_eq!(stats.current_balance, 8000);
    assert_eq!(stats.lifetime_deposited, 10000);
    assert_eq!(stats.lifetime_withdrawn, 0);
    assert_eq!(stats.lifetime_allocated, 2000);
}

#[test]
fn test_get_treasury_stats_full_lifecycle() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _admin, _token_address, token_client) = setup_with_council_and_token(&env);
    let depositor = Address::generate(&env);
    let to = Address::generate(&env);
    token_client.mint(&depositor, &50000);

    // Multiple deposits
    client.deposit(&depositor, &10000);
    client.deposit(&depositor, &5000);

    // Withdrawal
    client.withdraw(&to, &3000, &String::from_str(&env, "grant"));

    // Create program and allocate via public API
    let program_id =
        client.create_program(&String::from_str(&env, "Test Program"), &10000);
    client.allocate(&program_id, &4000);

    // Final stats check
    let stats = client.get_treasury_stats();
    assert_eq!(stats.current_balance, 8000); // 15000 - 3000 - 4000
    assert_eq!(stats.lifetime_deposited, 15000); // 10000 + 5000
    assert_eq!(stats.lifetime_withdrawn, 3000);
    assert_eq!(stats.lifetime_allocated, 4000);
}

// ── create_program() tests ────────────────────────────────────────────────────

/// Verify an admin council member can create a spending program, that the
/// returned ID starts at 1 and auto-increments, and the event is emitted.
#[test]
fn test_create_program_success() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _admin) = setup_with_council(&env);

    let id1 = client.create_program(&String::from_str(&env, "Relay Incentives"), &10_000);
    assert_eq!(id1, 1);

    let id2 = client.create_program(&String::from_str(&env, "Underserved Grants"), &5_000);
    assert_eq!(id2, 2);

    // Verify program is persisted with correct fields
    let program = client.get_program(&id1);
    assert_eq!(program.program_id, 1);
    assert_eq!(program.budget, 10_000);
    assert_eq!(program.spent, 0);
    assert!(program.active);

    // Verify the create_program event was emitted for each program
    let events = env.events().all();
    let treasury_events: soroban_sdk::Vec<_> = events
        .iter()
        .filter(|(contract, _, _)| contract == &client.address)
        .collect();
    assert_eq!(treasury_events.len(), 2);
}

/// Creating a program with budget <= 0 must fail with InvalidAmount.
#[test]
fn test_create_program_invalid_budget() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _admin) = setup_with_council(&env);

    // Zero budget
    let res = client.try_create_program(&String::from_str(&env, "Bad Program"), &0);
    assert_eq!(res, Err(Ok(crate::errors::ContractError::InvalidAmount)));

    // Negative budget
    let res = client.try_create_program(&String::from_str(&env, "Bad Program"), &-1);
    assert_eq!(res, Err(Ok(crate::errors::ContractError::InvalidAmount)));
}

/// Names shorter than 3 chars or longer than 64 chars must fail with InvalidProgramName.
#[test]
fn test_create_program_invalid_name() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _admin) = setup_with_council(&env);

    // Name too short (2 chars)
    let res = client.try_create_program(&String::from_str(&env, "AB"), &1_000);
    assert_eq!(
        res,
        Err(Ok(crate::errors::ContractError::InvalidProgramName))
    );

    // Name too long (65 chars)
    let long_name = String::from_str(
        &env,
        "AAAAAAAAAABBBBBBBBBBCCCCCCCCCCDDDDDDDDDDEEEEEEEEEEFFFFFFFFFFF1234",
    );
    // Confirm it is actually 65 chars
    assert_eq!(long_name.len(), 65);
    let res = client.try_create_program(&long_name, &1_000);
    assert_eq!(
        res,
        Err(Ok(crate::errors::ContractError::InvalidProgramName))
    );

    // Boundary: exactly 3 chars — should succeed
    let id = client.create_program(&String::from_str(&env, "ABC"), &1_000);
    assert_eq!(id, 1);

    // Boundary: exactly 64 chars — should succeed
    let name_64 = String::from_str(
        &env,
        "AAAAAAAAAABBBBBBBBBBCCCCCCCCCCDDDDDDDDDDEEEEEEEEEEFFFFFFFFFFF123",
    );
    assert_eq!(name_64.len(), 64);
    let id = client.create_program(&name_64, &1_000);
    assert_eq!(id, 2);
}

/// Calling create_program without admin council auth must panic.
#[test]
#[should_panic]
fn test_create_program_unauthorized() {
    let env = Env::default();
    // Deliberately no mock_all_auths — require_auth inside require_council_auth will panic.
    let (client, _admin) = setup_with_council(&env);
    client.create_program(&String::from_str(&env, "Unauthorized Program"), &1_000);
}

// ── update_program_budget() tests ────────────────────────────────────────────

/// Verify the budget of an existing program can be increased.
#[test]
fn test_update_program_budget_increase() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _admin) = setup_with_council(&env);

    let id = client.create_program(&String::from_str(&env, "Dev Fund"), &5_000);
    client.update_program_budget(&id, &10_000);

    let program = client.get_program(&id);
    assert_eq!(program.budget, 10_000);
}

/// Verify the budget can be decreased, provided it is not lower than already spent.
#[test]
fn test_update_program_budget_decrease() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _admin, _token_address, token_client) = setup_with_council_and_token(&env);
    let depositor = Address::generate(&env);
    token_client.mint(&depositor, &20_000);
    client.deposit(&depositor, &10_000);

    // Create program with budget 8_000, spend 2_000
    let id = client.create_program(&String::from_str(&env, "Dev Fund"), &8_000);
    client.allocate(&id, &2_000);

    // Decrease budget to 3_000 (still >= spent of 2_000)
    client.update_program_budget(&id, &3_000);

    let program = client.get_program(&id);
    assert_eq!(program.budget, 3_000);
    assert_eq!(program.spent, 2_000);
}

/// Trying to set budget below program.spent must fail with InvalidAmount.
#[test]
fn test_update_program_budget_below_spent() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _admin, _token_address, token_client) = setup_with_council_and_token(&env);
    let depositor = Address::generate(&env);
    token_client.mint(&depositor, &20_000);
    client.deposit(&depositor, &10_000);

    // Create program with budget 8_000, spend 5_000
    let id = client.create_program(&String::from_str(&env, "Dev Fund"), &8_000);
    client.allocate(&id, &5_000);

    // Attempt to lower budget to 3_000 (below spent of 5_000)
    let res = client.try_update_program_budget(&id, &3_000);
    assert_eq!(res, Err(Ok(crate::errors::ContractError::InvalidAmount)));
}

/// Updating the budget for a non-existent program ID must fail with ProgramNotFound.
#[test]
fn test_update_program_budget_not_found() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _admin) = setup_with_council(&env);

    let res = client.try_update_program_budget(&999, &5_000);
    assert_eq!(res, Err(Ok(crate::errors::ContractError::ProgramNotFound)));
}

/// A non-admin-council caller must not be able to update a program budget.
#[test]
#[should_panic]
fn test_update_program_budget_unauthorized() {
    let env = Env::default();
    // Create the contract and set up a council via storage, but do NOT mock_all_auths.
    let (client, _admin) = setup_with_council(&env);

    // Seed a program into storage without triggering auth (we can't call create_program
    // without auth either, so insert directly for setup).
    env.as_contract(&client.address, || {
        let program = SpendingProgram {
            program_id: 1,
            budget: 5_000,
            spent: 0,
            active: true,
            name: String::from_str(&env, "Test Program"),
        };
        storage::set_spending_program(&env, 1, program);
        storage::increment_program_count(&env);
    });

    // No auth provided — should panic
    client.update_program_budget(&1, &9_000);
}

// ── deactivate_program() tests ────────────────────────────────────────────────

/// Verify that an admin council member can deactivate an active program.
#[test]
fn test_deactivate_program_success() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _admin) = setup_with_council(&env);

    let id = client.create_program(&String::from_str(&env, "Relay Rewards"), &10_000);

    // Confirm it is active before deactivation
    let program = client.get_program(&id);
    assert!(program.active);

    client.deactivate_program(&id);

    let program = client.get_program(&id);
    assert!(!program.active);

    // Verify the deactivate_program event was emitted
    let events = env.events().all();
    let deactivate_events: soroban_sdk::Vec<_> = events
        .iter()
        .filter(|(contract, _, _)| contract == &client.address)
        .collect();
    // Two treasury events: one for create_program and one for deactivate_program
    assert_eq!(deactivate_events.len(), 2);
}

/// Deactivating a non-existent program ID must fail with ProgramNotFound.
#[test]
fn test_deactivate_program_not_found() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _admin) = setup_with_council(&env);

    let res = client.try_deactivate_program(&999);
    assert_eq!(res, Err(Ok(crate::errors::ContractError::ProgramNotFound)));
}

/// A non-admin-council caller must not be able to deactivate a program.
#[test]
#[should_panic]
fn test_deactivate_program_unauthorized() {
    let env = Env::default();
    // Set up council in storage without mocking auth
    let (client, _admin) = setup_with_council(&env);

    // Seed a program directly so we have something to target
    env.as_contract(&client.address, || {
        let program = SpendingProgram {
            program_id: 1,
            budget: 5_000,
            spent: 0,
            active: true,
            name: String::from_str(&env, "Active Program"),
        };
        storage::set_spending_program(&env, 1, program);
        storage::increment_program_count(&env);
    });

    // No auth provided — should panic
    client.deactivate_program(&1);
}

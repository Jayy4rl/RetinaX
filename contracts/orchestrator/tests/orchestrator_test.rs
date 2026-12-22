//! Integration tests for the orchestrator's workflow-template API (#583).
//!
//! These drive the contract through its generated client only, the way an
//! external caller would. Transaction execution (`start_transaction`,
//! rollback, timeouts) is covered by the unit suite in
//! `src/test_orchestrator.rs`, so it is not repeated here.

#![cfg(test)]

use common::transaction::{ContractType, TransactionError};
use orchestrator::workflow::WorkflowStep;
use orchestrator::{OrchestratorContract, OrchestratorContractClient};
use soroban_sdk::{testutils::Address as _, vec, Address, Env, String, Vec};

fn setup() -> (Env, OrchestratorContractClient<'static>, Address) {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(OrchestratorContract, ());
    let client = OrchestratorContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    client.initialize(&admin, &None);

    (env, client, admin)
}

fn s(env: &Env, value: &str) -> String {
    String::from_str(env, value)
}

fn step(env: &Env, contract_type: ContractType, function_name: &str) -> WorkflowStep {
    WorkflowStep {
        contract_type,
        function_name: s(env, function_name),
    }
}

fn one_step(env: &Env) -> Vec<WorkflowStep> {
    vec![env, step(env, ContractType::VisionRecords, "add_record")]
}

#[test]
fn template_lifecycle_create_deploy_and_query() {
    let (env, client, admin) = setup();
    let id = s(&env, "custom_flow");

    // Admin is the default governance account.
    let version = client.create_workflow_template(&admin, &id, &s(&env, "Custom"), &one_step(&env));
    assert_eq!(version, 1);

    // Created but not yet deployed.
    assert_eq!(
        client.try_get_deployed_workflow_version(&id),
        Err(Ok(TransactionError::TransactionNotFound))
    );

    client.deploy_workflow_template(&admin, &id, &version);
    assert_eq!(client.get_deployed_workflow_version(&id), 1);

    let stored = client.get_workflow_template(&id, &1);
    assert_eq!(stored.id, id);
    assert_eq!(stored.version, 1);
    assert!(!stored.built_in);
}

#[test]
fn template_preserves_multi_contract_step_order() {
    let (env, client, admin) = setup();
    let id = s(&env, "multi_step");
    let steps = vec![
        &env,
        step(&env, ContractType::Identity, "create_did"),
        step(&env, ContractType::Compliance, "check_consent"),
        step(&env, ContractType::VisionRecords, "add_record"),
    ];

    client.create_workflow_template(&admin, &id, &s(&env, "Multi"), &steps);
    let stored = client.get_workflow_template(&id, &1);

    assert_eq!(stored.steps.len(), 3);
    for (i, expected) in steps.iter().enumerate() {
        let actual = stored.steps.get(i as u32).unwrap();
        assert_eq!(actual.contract_type, expected.contract_type);
        assert_eq!(actual.function_name, expected.function_name);
    }
}

#[test]
fn unknown_templates_and_uninitialised_contract_return_typed_errors() {
    let (env, client, admin) = setup();
    let missing = s(&env, "does_not_exist");

    assert_eq!(
        client.try_get_workflow_template(&missing, &1).err(),
        Some(Ok(TransactionError::TransactionNotFound))
    );
    assert_eq!(
        client.try_deploy_workflow_template(&admin, &missing, &1),
        Err(Ok(TransactionError::TransactionNotFound))
    );

    // A saved template with a version that was never published.
    let id = s(&env, "custom_flow");
    client.create_workflow_template(&admin, &id, &s(&env, "Custom"), &one_step(&env));
    assert_eq!(
        client.try_deploy_workflow_template(&admin, &id, &2),
        Err(Ok(TransactionError::TransactionNotFound))
    );

    // Every template entry point refuses to run before initialize().
    let fresh = OrchestratorContractClient::new(&env, &env.register(OrchestratorContract, ()));
    assert_eq!(
        fresh.try_get_workflow_template(&id, &1).err(),
        Some(Ok(TransactionError::Unauthorized))
    );
    assert_eq!(
        fresh.try_create_workflow_template(&admin, &id, &s(&env, "Custom"), &one_step(&env)),
        Err(Ok(TransactionError::Unauthorized))
    );
}

#[test]
fn deployment_can_be_rolled_back_to_an_earlier_version() {
    let (env, client, admin) = setup();
    let id = s(&env, "custom_flow");

    let v1 = client.create_workflow_template(&admin, &id, &s(&env, "Custom"), &one_step(&env));
    let v2 = client.create_workflow_template(&admin, &id, &s(&env, "Custom v2"), &one_step(&env));
    assert_eq!((v1, v2), (1, 2));

    client.deploy_workflow_template(&admin, &id, &v2);
    assert_eq!(client.get_deployed_workflow_version(&id), 2);

    client.deploy_workflow_template(&admin, &id, &v1);
    assert_eq!(client.get_deployed_workflow_version(&id), 1);

    // Versions are immutable: v2 is still stored as published.
    assert_eq!(
        client.get_workflow_template(&id, &2).name,
        s(&env, "Custom v2")
    );
}

#[test]
fn separate_templates_version_independently() {
    let (env, client, admin) = setup();
    let a = s(&env, "flow_a");
    let b = s(&env, "flow_b");

    assert_eq!(
        client.create_workflow_template(&admin, &a, &s(&env, "A"), &one_step(&env)),
        1
    );
    assert_eq!(
        client.create_workflow_template(&admin, &a, &s(&env, "A"), &one_step(&env)),
        2
    );
    assert_eq!(
        client.create_workflow_template(&admin, &b, &s(&env, "B"), &one_step(&env)),
        1
    );

    client.deploy_workflow_template(&admin, &a, &2);
    client.deploy_workflow_template(&admin, &b, &1);
    assert_eq!(client.get_deployed_workflow_version(&a), 2);
    assert_eq!(client.get_deployed_workflow_version(&b), 1);
}

#[test]
fn built_in_templates_are_deployed_on_initialize_and_immutable() {
    let (env, client, admin) = setup();

    for id in ["patient_registration", "examination", "referral"] {
        let id = s(&env, id);
        assert_eq!(client.get_deployed_workflow_version(&id), 1);
        assert!(client.get_workflow_template(&id, &1).built_in);
    }

    assert_eq!(
        client.try_create_workflow_template(
            &admin,
            &s(&env, "examination"),
            &s(&env, "Hijacked"),
            &one_step(&env),
        ),
        Err(Ok(TransactionError::Unauthorized))
    );
}

#[test]
fn only_governance_can_publish_and_deploy() {
    let (env, client, admin) = setup();
    let id = s(&env, "custom_flow");
    let outsider = Address::generate(&env);

    assert_eq!(
        client.try_create_workflow_template(&outsider, &id, &s(&env, "X"), &one_step(&env)),
        Err(Ok(TransactionError::Unauthorized))
    );

    // Hand governance to a new account: the admin loses publish rights.
    let governance = Address::generate(&env);
    client.set_workflow_governance(&admin, &governance);
    assert_eq!(
        client.try_create_workflow_template(&admin, &id, &s(&env, "X"), &one_step(&env)),
        Err(Ok(TransactionError::Unauthorized))
    );

    let version = client.create_workflow_template(&governance, &id, &s(&env, "X"), &one_step(&env));
    assert_eq!(
        client.try_deploy_workflow_template(&outsider, &id, &version),
        Err(Ok(TransactionError::Unauthorized))
    );
    client.deploy_workflow_template(&governance, &id, &version);
}

#[test]
fn invalid_templates_are_rejected() {
    let (env, client, admin) = setup();
    let id = s(&env, "custom_flow");

    let empty: Vec<WorkflowStep> = Vec::new(&env);
    assert_eq!(
        client.try_create_workflow_template(&admin, &id, &s(&env, "Empty"), &empty),
        Err(Ok(TransactionError::InvalidInput))
    );
    assert_eq!(
        client.try_create_workflow_template(&admin, &id, &s(&env, ""), &one_step(&env)),
        Err(Ok(TransactionError::InvalidInput))
    );
    let bad_step = vec![&env, step(&env, ContractType::VisionRecords, "")];
    assert_eq!(
        client.try_create_workflow_template(&admin, &id, &s(&env, "Bad"), &bad_step),
        Err(Ok(TransactionError::InvalidInput))
    );

    // Nothing was saved by the rejected calls.
    assert_eq!(
        client.try_get_workflow_template(&id, &1).err(),
        Some(Ok(TransactionError::TransactionNotFound))
    );
}

//! FHIR R4 Appointment validation and status round-trip tests (issue #610).

#![allow(clippy::unwrap_used)]

use fhir::types::{
    Appointment, AppointmentParticipant, AppointmentStatus, FhirError, ParticipantStatus,
};
use fhir::validation::{
    validate_appointment_r4, MAX_APPOINTMENT_MINUTES, MAX_APPOINTMENT_PARTICIPANTS,
};
use fhir::{FhirContract, FhirContractClient};
use soroban_sdk::{testutils::Address as _, vec, Address, Env, String, Vec};

fn setup() -> (Env, FhirContractClient<'static>) {
    let env = Env::default();
    env.mock_all_auths();
    let contract_id = env.register(FhirContract, ());
    let client = FhirContractClient::new(&env, &contract_id);
    client.initialize(&Address::generate(&env));
    (env, client)
}

fn participant(env: &Env, actor: &str, ptype: &str, status: ParticipantStatus) -> AppointmentParticipant {
    AppointmentParticipant {
        actor_id: String::from_str(env, actor),
        participant_type: String::from_str(env, ptype),
        status,
    }
}

fn booked_appointment(env: &Env) -> Appointment {
    Appointment {
        id: String::from_str(env, "appt-001"),
        status: AppointmentStatus::Booked,
        start: 1_700_000_000,
        end: 1_700_001_800,
        minutes_duration: 30,
        participants: vec![
            env,
            participant(env, "pt-7f3a9c", "patient", ParticipantStatus::Accepted),
            participant(env, "pr-1122aa", "ATND", ParticipantStatus::Accepted),
        ],
        cancelation_reason_code: String::from_str(env, ""),
    }
}

#[test]
fn all_r4_statuses_round_trip_code_strings() {
    let statuses = [
        (AppointmentStatus::Proposed, "proposed"),
        (AppointmentStatus::Pending, "pending"),
        (AppointmentStatus::Booked, "booked"),
        (AppointmentStatus::Arrived, "arrived"),
        (AppointmentStatus::Fulfilled, "fulfilled"),
        (AppointmentStatus::Cancelled, "cancelled"),
        (AppointmentStatus::NoShow, "noshow"),
        (AppointmentStatus::EnteredInError, "entered-in-error"),
        (AppointmentStatus::CheckedIn, "checked-in"),
        (AppointmentStatus::Waitlist, "waitlist"),
    ];
    for (status, code) in statuses {
        assert_eq!(status.as_fhir_code(), code);
        assert_eq!(AppointmentStatus::from_fhir_code(code), Some(status));
    }
    assert_eq!(AppointmentStatus::from_fhir_code("rescheduled"), None);
}

#[test]
fn valid_booked_appointment_passes_on_contract() {
    let (env, client) = setup();
    let appt = booked_appointment(&env);
    assert_eq!(validate_appointment_r4(&appt), Ok(()));
    client.validate_appointment(&appt);
}

#[test]
fn app1_participant_requires_actor_or_type() {
    let env = Env::default();
    let mut appt = booked_appointment(&env);
    appt.participants = Vec::new(&env);
    assert_eq!(
        validate_appointment_r4(&appt),
        Err(FhirError::InvalidRecordData)
    );

    appt.participants = vec![&env, participant(&env, "", "", ParticipantStatus::Tentative)];
    assert_eq!(
        validate_appointment_r4(&appt),
        Err(FhirError::InvalidRecordData)
    );

    // Free-text actor rejected.
    appt.participants = vec![
        &env,
        participant(&env, "Jane Doe", "", ParticipantStatus::Accepted),
    ];
    assert_eq!(validate_appointment_r4(&appt), Err(FhirError::InvalidPayload));

    // Too many participants rejected.
    let mut many = Vec::new(&env);
    for _ in 0..=MAX_APPOINTMENT_PARTICIPANTS {
        many.push_back(participant(&env, "pt-1", "", ParticipantStatus::Accepted));
    }
    appt.participants = many;
    assert_eq!(
        validate_appointment_r4(&appt),
        Err(FhirError::InvalidRecordData)
    );
}

#[test]
fn app2_and_app3_time_invariants() {
    let env = Env::default();
    // app-2: start without end rejected.
    let mut appt = booked_appointment(&env);
    appt.end = 0;
    assert_eq!(
        validate_appointment_r4(&appt),
        Err(FhirError::InvalidRecordData)
    );

    // app-3: missing both times rejected for booked, allowed for proposed/cancelled/waitlist.
    appt.start = 0;
    appt.end = 0;
    appt.minutes_duration = 0;
    assert_eq!(
        validate_appointment_r4(&appt),
        Err(FhirError::InvalidRecordData)
    );
    for status in [
        AppointmentStatus::Proposed,
        AppointmentStatus::Cancelled,
        AppointmentStatus::Waitlist,
    ] {
        appt.status = status;
        assert_eq!(validate_appointment_r4(&appt), Ok(()));
    }

    // end <= start rejected.
    let mut bad_order = booked_appointment(&env);
    bad_order.end = bad_order.start;
    assert_eq!(
        validate_appointment_r4(&bad_order),
        Err(FhirError::InvalidRecordData)
    );

    // minutes_duration exceeding window or max rejected.
    let mut bad_dur = booked_appointment(&env);
    bad_dur.minutes_duration = 31;
    assert_eq!(
        validate_appointment_r4(&bad_dur),
        Err(FhirError::InvalidRecordData)
    );
    bad_dur.minutes_duration = MAX_APPOINTMENT_MINUTES + 1;
    assert_eq!(
        validate_appointment_r4(&bad_dur),
        Err(FhirError::InvalidRecordData)
    );
}

#[test]
fn app4_cancelation_reason_invariant() {
    let env = Env::default();
    let mut appt = booked_appointment(&env);
    appt.cancelation_reason_code = String::from_str(&env, "pat-crs");
    assert_eq!(
        validate_appointment_r4(&appt),
        Err(FhirError::InvalidRecordData)
    );

    for status in [AppointmentStatus::Cancelled, AppointmentStatus::NoShow] {
        appt.status = status;
        assert_eq!(validate_appointment_r4(&appt), Ok(()));
    }

    // Free-text reason rejected.
    appt.cancelation_reason_code = String::from_str(&env, "patient stuck in traffic");
    assert_eq!(validate_appointment_r4(&appt), Err(FhirError::InvalidPayload));
}

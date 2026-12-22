use soroban_sdk::{contracttype, symbol_short, Address, Env, String, Symbol, Vec};

// ── Storage keys ──────────────────────────────────────────────
pub const APPT_CTR: Symbol = symbol_short!("APPT_CTR");
const APPT_RECORD: Symbol = symbol_short!("APPT_REC");
const APPT_PATIENT: Symbol = symbol_short!("APPT_PAT");
const APPT_PROVIDER: Symbol = symbol_short!("APPT_PROV");
const APPT_HISTORY: Symbol = symbol_short!("APPT_HIST");

const TTL_THRESHOLD: u32 = 5184000;
const TTL_EXTEND_TO: u32 = 10368000;

/// Extends the time-to-live (TTL) for appointment storage keys.
fn extend_ttl_appointment_key(env: &Env, key: &(Symbol, u64)) {
    env.storage()
        .persistent()
        .extend_ttl(key, TTL_THRESHOLD, TTL_EXTEND_TO);
}

/// Extends the time-to-live (TTL) for appointment by patient keys.
fn extend_ttl_appointment_patient_key(env: &Env, key: &(Symbol, Address, u64)) {
    env.storage()
        .persistent()
        .extend_ttl(key, TTL_THRESHOLD, TTL_EXTEND_TO);
}

/// Extends the time-to-live (TTL) for appointment by provider keys.
fn extend_ttl_appointment_provider_key(env: &Env, key: &(Symbol, Address, u64)) {
    env.storage()
        .persistent()
        .extend_ttl(key, TTL_THRESHOLD, TTL_EXTEND_TO);
}

// ── Types ─────────────────────────────────────────────────────

/// Status of an appointment
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum AppointmentStatus {
    None = 0, // Used for history entries when there's no previous status
    Scheduled = 1,
    Confirmed = 2,
    Completed = 3,
    Cancelled = 4,
    NoShow = 5,
    Rescheduled = 6,
}

impl AppointmentStatus {
    /// Map a RetinaX [`AppointmentStatus`] to its canonical FHIR R4
    /// `Appointment.status` code (`http://hl7.org/fhir/appointmentstatus`).
    ///
    /// Lossy mappings (see `docs/appointment-scheduling.md`):
    /// - `None` (internal history sentinel) -> `"proposed"`
    /// - `Rescheduled` (no R4 equivalent) -> `"pending"`
    pub fn to_fhir_r4_status(&self) -> &'static str {
        match self {
            AppointmentStatus::None => "proposed",
            AppointmentStatus::Scheduled => "pending",
            AppointmentStatus::Confirmed => "booked",
            AppointmentStatus::Completed => "fulfilled",
            AppointmentStatus::Cancelled => "cancelled",
            AppointmentStatus::NoShow => "noshow",
            AppointmentStatus::Rescheduled => "pending",
        }
    }

    /// Map a canonical FHIR R4 `Appointment.status` code back to a RetinaX
    /// [`AppointmentStatus`].
    ///
    /// Lossy mappings:
    /// - `"proposed"` -> `None`
    /// - `"arrived"` | `"checked-in"` -> `Confirmed`
    /// - `"entered-in-error"` -> `Cancelled`
    /// - `"waitlist"` -> `Scheduled`
    /// - `"pending"` -> `Scheduled` (cannot distinguish from `Rescheduled`)
    pub fn from_fhir_r4_status(code: &str) -> Option<Self> {
        match code {
            "proposed" => Some(AppointmentStatus::None),
            "pending" => Some(AppointmentStatus::Scheduled),
            "booked" | "arrived" | "checked-in" => Some(AppointmentStatus::Confirmed),
            "fulfilled" => Some(AppointmentStatus::Completed),
            "cancelled" | "entered-in-error" => Some(AppointmentStatus::Cancelled),
            "noshow" => Some(AppointmentStatus::NoShow),
            "waitlist" => Some(AppointmentStatus::Scheduled),
            _ => None,
        }
    }

    /// Returns `true` when converting this status to FHIR R4 and back loses
    /// information (`None` and `Rescheduled`).
    pub fn is_fhir_mapping_lossy(&self) -> bool {
        matches!(self, AppointmentStatus::None | AppointmentStatus::Rescheduled)
    }
}

/// Type of appointment
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum AppointmentType {
    Examination = 1,
    Consultation = 2,
    FollowUp = 3,
    Surgery = 4,
    Emergency = 5,
    Routine = 6,
}

/// An appointment record
#[contracttype]
#[derive(Clone, Debug)]
pub struct Appointment {
    pub id: u64,
    pub patient: Address,
    pub provider: Address,
    pub appointment_type: AppointmentType,
    pub scheduled_at: u64,
    pub duration_minutes: u32,
    pub status: AppointmentStatus,
    pub notes: Option<String>,
    pub created_at: u64,
    pub updated_at: u64,
    pub verified_at: Option<u64>,
    pub verified_by: Option<Address>,
    pub reminder_sent: bool,
}

/// Appointment history entry for tracking changes
#[contracttype]
#[derive(Clone, Debug)]
pub struct AppointmentHistoryEntry {
    pub appointment_id: u64,
    pub action: String, // e.g. "CREATED", "CONFIRMED", "CANCELLED", "RESCHEDULED", "COMPLETED"
    pub actor: Address,
    pub timestamp: u64,
    pub previous_status: AppointmentStatus, // Use AppointmentStatus::None when there's no previous status
    pub new_status: AppointmentStatus,
    pub notes: Option<String>,
}

// ── Storage Functions ────────────────────────────────────────

/// Increments and returns the next appointment ID
pub fn increment_appointment_counter(env: &Env) -> u64 {
    let current: u64 = env.storage().instance().get(&APPT_CTR).unwrap_or(0);
    let next = current + 1;
    env.storage().instance().set(&APPT_CTR, &next);
    next
}

/// Stores an appointment record
pub fn set_appointment(env: &Env, appointment: &Appointment) {
    let key = (APPT_RECORD, appointment.id);
    env.storage().persistent().set(&key, appointment);
    extend_ttl_appointment_key(env, &key);

    // Index by patient for quick lookup
    let patient_key = (APPT_PATIENT, appointment.patient.clone(), appointment.id);
    env.storage().persistent().set(&patient_key, &true);
    extend_ttl_appointment_patient_key(env, &patient_key);

    // Index by provider for quick lookup
    let provider_key = (APPT_PROVIDER, appointment.provider.clone(), appointment.id);
    env.storage().persistent().set(&provider_key, &true);
    extend_ttl_appointment_provider_key(env, &provider_key);
}

/// Retrieves an appointment by ID
pub fn get_appointment(env: &Env, appointment_id: u64) -> Option<Appointment> {
    let key = (APPT_RECORD, appointment_id);
    env.storage().persistent().get(&key)
}

/// Gets all appointments for a patient
pub fn get_patient_appointments(env: &Env, patient: &Address) -> Vec<Appointment> {
    let mut appointments = Vec::new(env);
    let counter: u64 = env.storage().instance().get(&APPT_CTR).unwrap_or(0);
    let start_id = if counter > 100 { counter - 100 } else { 1 };

    for id in start_id..=counter {
        let key = (APPT_RECORD, id);
        if let Some(appointment) = env.storage().persistent().get::<_, Appointment>(&key) {
            if appointment.patient == *patient {
                appointments.push_back(appointment);
            }
        }
    }
    appointments
}

/// Gets all appointments for a provider
pub fn get_provider_appointments(env: &Env, provider: &Address) -> Vec<Appointment> {
    let mut appointments = Vec::new(env);
    let counter: u64 = env.storage().instance().get(&APPT_CTR).unwrap_or(0);
    let start_id = if counter > 100 { counter - 100 } else { 1 };

    for id in start_id..=counter {
        let key = (APPT_RECORD, id);
        if let Some(appointment) = env.storage().persistent().get::<_, Appointment>(&key) {
            if appointment.provider == *provider {
                appointments.push_back(appointment);
            }
        }
    }
    appointments
}

/// Gets upcoming appointments for a patient (scheduled time in the future)
pub fn get_upcoming_patient_appointments(env: &Env, patient: &Address) -> Vec<Appointment> {
    let mut appointments = Vec::new(env);
    let current_time = env.ledger().timestamp();
    let counter: u64 = env.storage().instance().get(&APPT_CTR).unwrap_or(0);
    let start_id = if counter > 100 { counter - 100 } else { 1 };

    for id in start_id..=counter {
        let key = (APPT_RECORD, id);
        if let Some(appointment) = env.storage().persistent().get::<_, Appointment>(&key) {
            if appointment.patient == *patient
                && appointment.scheduled_at > current_time
                && (appointment.status == AppointmentStatus::Scheduled
                    || appointment.status == AppointmentStatus::Confirmed)
            {
                appointments.push_back(appointment);
            }
        }
    }
    appointments
}

/// Adds a history entry for an appointment
pub fn add_history_entry(env: &Env, entry: &AppointmentHistoryEntry) {
    let key = (APPT_HISTORY, entry.appointment_id);
    let mut history: Vec<AppointmentHistoryEntry> = env
        .storage()
        .persistent()
        .get(&key)
        .unwrap_or(Vec::new(env));

    history.push_back(entry.clone());

    // Limit history to 1000 entries per appointment
    if history.len() > 1000 {
        let mut new_history = Vec::new(env);
        for i in 1..history.len() {
            if let Some(entry) = history.get(i) {
                new_history.push_back(entry);
            }
        }
        history = new_history;
    }

    env.storage().persistent().set(&key, &history);
    extend_ttl_appointment_key(env, &key);
}

/// Retrieves history entries for an appointment
pub fn get_appointment_history(env: &Env, appointment_id: u64) -> Vec<AppointmentHistoryEntry> {
    let key = (APPT_HISTORY, appointment_id);
    env.storage()
        .persistent()
        .get(&key)
        .unwrap_or(Vec::new(env))
}

/// Gets appointments that need reminders (scheduled within reminder window)
pub fn get_appointments_needing_reminders(
    env: &Env,
    reminder_window_seconds: u64,
) -> Vec<Appointment> {
    let mut appointments = Vec::new(env);
    let current_time = env.ledger().timestamp();
    let reminder_threshold = current_time + reminder_window_seconds;
    let counter: u64 = env.storage().instance().get(&APPT_CTR).unwrap_or(0);
    let start_id = if counter > 100 { counter - 100 } else { 1 };

    for id in start_id..=counter {
        let key = (APPT_RECORD, id);
        if let Some(appointment) = env.storage().persistent().get::<_, Appointment>(&key) {
            if appointment.scheduled_at <= reminder_threshold
                && appointment.scheduled_at > current_time
                && !appointment.reminder_sent
                && (appointment.status == AppointmentStatus::Scheduled
                    || appointment.status == AppointmentStatus::Confirmed)
            {
                appointments.push_back(appointment);
            }
        }
    }
    appointments
}

impl Appointment {
    /// Validate participant distinctness and scheduling time bounds before
    /// FHIR R4 export or storage.
    ///
    /// Rules:
    /// - `patient != provider`
    /// - `scheduled_at > 0`
    /// - `duration_minutes` in `1..=480`
    /// - `scheduled_at + duration_minutes * 60` does not overflow `u64`
    ///
    /// Complexity: O(1) time and space.
    pub fn validate_participants_and_time(&self) -> bool {
        if self.patient == self.provider {
            return false;
        }
        if self.scheduled_at == 0 {
            return false;
        }
        if self.duration_minutes == 0 || self.duration_minutes > 480 {
            return false;
        }
        let duration_secs = u64::from(self.duration_minutes) * 60;
        self.scheduled_at.checked_add(duration_secs).is_some()
    }

    /// Compute the FHIR R4 `end` Unix timestamp from `scheduled_at` and
    /// `duration_minutes`, returning `None` on invalid time/duration.
    pub fn end_timestamp(&self) -> Option<u64> {
        if !self.validate_participants_and_time() {
            return None;
        }
        self.scheduled_at
            .checked_add(u64::from(self.duration_minutes) * 60)
    }
}

/// Marks an appointment's reminder as sent
pub fn mark_reminder_sent(env: &Env, appointment_id: u64) -> Option<Appointment> {
    let key = (APPT_RECORD, appointment_id);
    if let Some(mut appointment) = env.storage().persistent().get::<_, Appointment>(&key) {
        appointment.reminder_sent = true;
        appointment.updated_at = env.ledger().timestamp();
        env.storage().persistent().set(&key, &appointment);
        extend_ttl_appointment_key(env, &key);
        Some(appointment)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use soroban_sdk::testutils::Address as _;

    #[test]
    fn fhir_r4_status_round_trip_covers_every_variant() {
        let exact = [
            (AppointmentStatus::Scheduled, "pending"),
            (AppointmentStatus::Confirmed, "booked"),
            (AppointmentStatus::Completed, "fulfilled"),
            (AppointmentStatus::Cancelled, "cancelled"),
            (AppointmentStatus::NoShow, "noshow"),
        ];
        for (status, code) in exact {
            assert_eq!(status.to_fhir_r4_status(), code);
            assert_eq!(AppointmentStatus::from_fhir_r4_status(code), Some(status.clone()));
            assert!(!status.is_fhir_mapping_lossy());
        }

        // Lossy mappings documented in docs/appointment-scheduling.md
        assert_eq!(AppointmentStatus::None.to_fhir_r4_status(), "proposed");
        assert_eq!(
            AppointmentStatus::from_fhir_r4_status("proposed"),
            Some(AppointmentStatus::None)
        );
        assert!(AppointmentStatus::None.is_fhir_mapping_lossy());

        assert_eq!(AppointmentStatus::Rescheduled.to_fhir_r4_status(), "pending");
        assert_eq!(
            AppointmentStatus::from_fhir_r4_status("pending"),
            Some(AppointmentStatus::Scheduled)
        );
        assert!(AppointmentStatus::Rescheduled.is_fhir_mapping_lossy());

        // Additional R4 codes collapse cleanly into RetinaX statuses.
        assert_eq!(
            AppointmentStatus::from_fhir_r4_status("arrived"),
            Some(AppointmentStatus::Confirmed)
        );
        assert_eq!(
            AppointmentStatus::from_fhir_r4_status("checked-in"),
            Some(AppointmentStatus::Confirmed)
        );
        assert_eq!(
            AppointmentStatus::from_fhir_r4_status("entered-in-error"),
            Some(AppointmentStatus::Cancelled)
        );
        assert_eq!(
            AppointmentStatus::from_fhir_r4_status("waitlist"),
            Some(AppointmentStatus::Scheduled)
        );
        assert_eq!(AppointmentStatus::from_fhir_r4_status("unknown"), None);
    }

    #[test]
    fn validate_participants_and_time_checks_bounds() {
        let env = Env::default();
        let patient = Address::generate(&env);
        let provider = Address::generate(&env);
        let mut appt = Appointment {
            id: 1,
            patient: patient.clone(),
            provider: provider.clone(),
            appointment_type: AppointmentType::Examination,
            scheduled_at: 1_700_000_000,
            duration_minutes: 30,
            status: AppointmentStatus::Scheduled,
            notes: None,
            created_at: 1_699_999_000,
            updated_at: 1_699_999_000,
            verified_at: None,
            verified_by: None,
            reminder_sent: false,
        };
        assert!(appt.validate_participants_and_time());
        assert_eq!(appt.end_timestamp(), Some(1_700_001_800));

        // Same participant rejected.
        appt.provider = patient.clone();
        assert!(!appt.validate_participants_and_time());
        appt.provider = provider;

        // Invalid durations rejected.
        appt.duration_minutes = 0;
        assert!(!appt.validate_participants_and_time());
        appt.duration_minutes = 481;
        assert!(!appt.validate_participants_and_time());
        appt.duration_minutes = 30;

        // Zero or overflowing start timestamp rejected.
        appt.scheduled_at = 0;
        assert!(!appt.validate_participants_and_time());
        appt.scheduled_at = u64::MAX;
        assert!(!appt.validate_participants_and_time());
    }
}

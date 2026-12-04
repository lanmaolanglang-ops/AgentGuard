//! Cancellation identifies one existing execution; its ACK never proves a stop.
use super::{
    authorization::{monotonic_ms, now_ms},
    checked, error,
};
use agentguard_protocol::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

mod uuid_text {
    use serde::{Deserialize, Deserializer, Serializer};
    use uuid::Uuid;

    pub fn serialize<S: Serializer>(value: &Uuid, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&value.to_string())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Uuid, D::Error> {
        let raw = String::deserialize(deserializer)?;
        let value = Uuid::parse_str(&raw).map_err(|_| serde::de::Error::custom("invalid UUID"))?;
        if raw != value.to_string() {
            return Err(serde::de::Error::custom("noncanonical UUID"));
        }
        Ok(value)
    }
}

/// A generation is the fixed process/preparation instance tuple, not a PID.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Generation {
    #[serde(with = "uuid_text")]
    core_epoch: Uuid,
    #[serde(with = "uuid_text")]
    os_boot_id: Uuid,
    #[serde(with = "uuid_text")]
    prepared_id: Uuid,
    #[serde(with = "uuid_text")]
    broker_instance: Uuid,
    #[serde(with = "uuid_text")]
    worker_instance: Uuid,
}

impl Generation {
    pub fn new(
        core_epoch: Uuid,
        os_boot_id: Uuid,
        prepared_id: Uuid,
        broker_instance: Uuid,
        worker_instance: Uuid,
    ) -> Self {
        Self {
            core_epoch,
            os_boot_id,
            prepared_id,
            broker_instance,
            worker_instance,
        }
    }

    fn valid(&self) -> bool {
        ![
            self.core_epoch,
            self.os_boot_id,
            self.prepared_id,
            self.broker_instance,
            self.worker_instance,
        ]
        .iter()
        .any(Uuid::is_nil)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Operation {
    Cancel,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Reason {
    UserRequested,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    version: u8,
    op: Operation,
    #[serde(with = "uuid_text")]
    execution_id: Uuid,
    #[serde(with = "uuid_text")]
    operation_id: Uuid,
    generation: Generation,
    reason: Reason,
    deadline_utc_ms: u64,
    deadline_monotonic_ms: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum AckType {
    CancelAck,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Acknowledgement {
    #[serde(rename = "type")]
    kind: AckType,
    request: Request,
    termination_confirmed: bool,
}

/// Both peers construct this only from their authenticated Launch and already
/// verified instance context. A Cancel message can never create this binding.
pub struct Binding {
    request: Request,
}

impl Binding {
    pub fn from_launch(launch: &Value, generation: Generation, operation_id: Uuid) -> Result<Self> {
        let parse_id = |field: &str| -> Result<Uuid> {
            checked(
                serde_json::from_value::<CanonicalUuid>(launch[field].clone()),
                "cancel_launch_binding",
            )
            .map(|id| id.0)
        };
        if launch["op"] != "launch"
            || parse_id("operation_id")? != operation_id
            || parse_id("os_boot_id")? != generation.os_boot_id
        {
            return Err(error("cancel_launch_binding"));
        }
        let binding = Self {
            request: Request {
                version: 1,
                op: Operation::Cancel,
                execution_id: parse_id("launch_id")?,
                operation_id,
                generation,
                reason: Reason::UserRequested,
                deadline_utc_ms: launch["deadline_ms"]
                    .as_u64()
                    .ok_or_else(|| error("cancel_launch_binding"))?,
                deadline_monotonic_ms: launch["deadline_monotonic_ms"]
                    .as_u64()
                    .ok_or_else(|| error("cancel_launch_binding"))?,
            },
        };
        binding.current()?;
        Ok(binding)
    }

    fn validate_at(&self, utc: u64, mono: u64, boot: Uuid) -> Result<()> {
        if self.request.version != 1
            || self.request.execution_id.is_nil()
            || self.request.operation_id.is_nil()
            || !self.request.generation.valid()
            || self.request.generation.os_boot_id != boot
            || self.request.deadline_utc_ms <= utc
            || self.request.deadline_monotonic_ms <= mono
            || self.request.deadline_utc_ms - utc > super::lease::MAX_LEASE_MS
            || self.request.deadline_monotonic_ms - mono > super::lease::MAX_LEASE_MS
        {
            return Err(error("cancel_expired_or_invalid"));
        }
        Ok(())
    }

    fn current(&self) -> Result<()> {
        self.validate_at(now_ms(), monotonic_ms(), crate::windows::os_boot_id()?)
    }

    pub fn command(&self) -> Result<Value> {
        self.current()?;
        checked(serde_json::to_value(&self.request), "cancel_encoding")
    }

    fn acknowledge_at(&self, value: Value, utc: u64, mono: u64, boot: Uuid) -> Result<Value> {
        self.validate_at(utc, mono, boot)?;
        let request: Request = checked(serde_json::from_value(value), "cancel_structure")?;
        if request != self.request {
            return Err(error("cancel_binding"));
        }
        checked(
            serde_json::to_value(Acknowledgement {
                kind: AckType::CancelAck,
                request,
                termination_confirmed: false,
            }),
            "cancel_ack_encoding",
        )
    }

    pub fn acknowledge(&self, value: Value) -> Result<Value> {
        self.acknowledge_at(
            value,
            now_ms(),
            monotonic_ms(),
            crate::windows::os_boot_id()?,
        )
    }

    fn accept_ack_at(&self, value: Value, utc: u64, mono: u64, boot: Uuid) -> Result<()> {
        self.validate_at(utc, mono, boot)?;
        let ack: Acknowledgement = checked(serde_json::from_value(value), "cancel_ack_structure")?;
        if ack.request != self.request || ack.termination_confirmed {
            return Err(error("cancel_ack_binding"));
        }
        Ok(())
    }

    pub fn accept_ack(&self, value: Value) -> Result<()> {
        self.accept_ack_at(
            value,
            now_ms(),
            monotonic_ms(),
            crate::windows::os_boot_id()?,
        )
    }
}

#[derive(Deserialize)]
struct CanonicalUuid(#[serde(with = "uuid_text")] Uuid);

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn binding() -> Binding {
        Binding {
            request: Request {
                version: 1,
                op: Operation::Cancel,
                execution_id: Uuid::from_u128(1),
                operation_id: Uuid::from_u128(2),
                generation: Generation::new(
                    Uuid::from_u128(3),
                    Uuid::from_u128(4),
                    Uuid::from_u128(5),
                    Uuid::from_u128(6),
                    Uuid::from_u128(7),
                ),
                reason: Reason::UserRequested,
                deadline_utc_ms: 10_000,
                deadline_monotonic_ms: 9000,
            },
        }
    }

    fn command() -> Value {
        serde_json::to_value(binding().request).unwrap()
    }

    fn accepted(value: Value) -> Result<Value> {
        binding().acknowledge_at(value, 1000, 100, Uuid::from_u128(4))
    }

    #[test]
    fn cancel_ack_binds_the_actual_execution_and_does_not_claim_termination() {
        let ack = accepted(command()).unwrap();
        assert_eq!(ack["termination_confirmed"], false);
        assert_eq!(ack["request"], command());
        binding()
            .accept_ack_at(ack, 1001, 101, Uuid::from_u128(4))
            .unwrap();
    }

    #[test]
    fn cancel_binding_is_created_from_the_authenticated_launch_and_known_context() {
        let boot = crate::windows::os_boot_id().unwrap();
        let generation = Generation::new(
            Uuid::from_u128(3),
            boot,
            Uuid::from_u128(5),
            Uuid::from_u128(6),
            Uuid::from_u128(7),
        );
        let launch = json!({
            "op":"launch",
            "launch_id":Uuid::from_u128(1).to_string(),
            "operation_id":Uuid::from_u128(2).to_string(),
            "os_boot_id":boot.to_string(),
            "deadline_ms":now_ms() + 10_000,
            "deadline_monotonic_ms":monotonic_ms() + 10_000,
        });
        let created = Binding::from_launch(&launch, generation.clone(), Uuid::from_u128(2))
            .unwrap()
            .command()
            .unwrap();
        assert_eq!(created["execution_id"], launch["launch_id"]);
        assert_eq!(
            created["generation"],
            serde_json::to_value(&generation).unwrap()
        );
        assert_eq!(created["deadline_utc_ms"], launch["deadline_ms"]);
        assert_eq!(
            created["deadline_monotonic_ms"],
            launch["deadline_monotonic_ms"]
        );
        assert!(Binding::from_launch(&launch, generation.clone(), Uuid::from_u128(99)).is_err());
        for (field, value) in [
            ("launch_id", json!(Uuid::nil().to_string())),
            ("operation_id", json!(Uuid::from_u128(99).to_string())),
            ("os_boot_id", json!(Uuid::from_u128(99).to_string())),
            ("deadline_ms", json!(0)),
            ("deadline_monotonic_ms", json!(0)),
        ] {
            let mut changed = launch.clone();
            changed[field] = value;
            assert!(
                Binding::from_launch(&changed, generation.clone(), Uuid::from_u128(2)).is_err()
            );
        }
    }

    #[test]
    fn cancel_rejects_every_missing_security_field_and_unknown_fields() {
        for field in command().as_object().unwrap().keys() {
            let mut request = command();
            request.as_object_mut().unwrap().remove(field);
            assert!(accepted(request).is_err(), "missing {field}");
        }
        for field in command()["generation"].as_object().unwrap().keys() {
            let mut request = command();
            request["generation"].as_object_mut().unwrap().remove(field);
            assert!(accepted(request).is_err(), "missing generation.{field}");
        }
        let mut request = command();
        request["extra"] = json!(true);
        assert!(accepted(request).is_err());
        let mut request = command();
        request["generation"]["extra"] = json!(true);
        assert!(accepted(request).is_err());
        let duplicate = serde_json::to_string(&command()).unwrap().replacen(
            '{',
            "{\"reason\":\"user_requested\",",
            1,
        );
        assert!(agentguard_protocol::parse::parse_json(duplicate.as_bytes()).is_err());
    }

    #[test]
    fn cancel_rejects_other_execution_generation_reason_and_changed_deadlines() {
        for field in ["execution_id", "operation_id"] {
            let mut request = command();
            request[field] = json!(Uuid::from_u128(99).to_string());
            assert!(accepted(request).is_err(), "changed {field}");
        }
        for field in command()["generation"].as_object().unwrap().keys() {
            let mut request = command();
            request["generation"][field] = json!(Uuid::from_u128(99).to_string());
            assert!(accepted(request).is_err(), "changed generation.{field}");
        }
        for field in ["deadline_utc_ms", "deadline_monotonic_ms"] {
            for value in [999, 20_000] {
                let mut request = command();
                request[field] = json!(value);
                assert!(accepted(request).is_err(), "changed {field}");
            }
        }
        for (field, value) in [
            ("version", json!(2)),
            ("op", json!("launch")),
            ("reason", json!("arbitrary reason")),
            ("execution_id", json!("00000000000000000000000000000001")),
            ("execution_id", json!(Uuid::nil().to_string())),
        ] {
            let mut request = command();
            request[field] = value;
            assert!(accepted(request).is_err(), "invalid {field}");
        }
    }

    #[test]
    fn cancel_and_ack_expire_at_either_original_deadline_or_boot_change() {
        let ack = accepted(command()).unwrap();
        for (utc, mono, boot) in [(10_000, 100, 4), (1000, 9000, 4), (1000, 100, 99)] {
            assert!(
                binding()
                    .acknowledge_at(command(), utc, mono, Uuid::from_u128(boot))
                    .is_err()
            );
            assert!(
                binding()
                    .accept_ack_at(ack.clone(), utc, mono, Uuid::from_u128(boot))
                    .is_err()
            );
        }
    }

    #[test]
    fn cancel_ack_rejects_stop_claim_and_malformed_or_unbound_messages() {
        let ack = accepted(command()).unwrap();
        for field in ack.as_object().unwrap().keys() {
            let mut changed = ack.clone();
            changed.as_object_mut().unwrap().remove(field);
            assert!(
                binding()
                    .accept_ack_at(changed, 1001, 101, Uuid::from_u128(4))
                    .is_err()
            );
        }
        let mut changed = ack.clone();
        changed["termination_confirmed"] = json!(true);
        let mut wrong_id = ack.clone();
        wrong_id["request"]["execution_id"] = json!(Uuid::from_u128(99).to_string());
        let mut extra = ack.clone();
        extra["extra"] = json!(true);
        for value in [changed, wrong_id, extra, command()] {
            assert!(
                binding()
                    .accept_ack_at(value, 1001, 101, Uuid::from_u128(4))
                    .is_err()
            );
        }
    }
}

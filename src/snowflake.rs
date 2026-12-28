use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::ApiError;

pub const SNOWFLAKE_EPOCH: i64 = 1_577_836_800_000; // 2020-01-01T00:00:00Z

pub struct SnowflakeGen {
    worker_id: u64,
    last_timestamp: i64,
    sequence: u64,
}

impl SnowflakeGen {
    pub fn new(worker_id: u64) -> Result<Self, String> {
        if worker_id > 1023 {
            return Err(format!(
                "SNOWFLAKE_WORKER_ID 必须是 0..1023 的整数，当前为 {worker_id}"
            ));
        }
        Ok(Self {
            worker_id,
            last_timestamp: -1,
            sequence: 0,
        })
    }

    fn current_ms() -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0)
    }

    pub fn next_id(&mut self) -> Result<String, ApiError> {
        let mut timestamp = Self::current_ms();
        if timestamp < SNOWFLAKE_EPOCH {
            return Err(ApiError::internal());
        }
        if timestamp < self.last_timestamp {
            let limit = self.last_timestamp + 2000;
            while timestamp < self.last_timestamp {
                std::thread::sleep(std::time::Duration::from_millis(1));
                timestamp = Self::current_ms();
                if timestamp > limit {
                    tracing::error!("检测到系统时钟回拨，拒绝生成重复 ID");
                    return Err(ApiError::internal());
                }
            }
        }
        if timestamp == self.last_timestamp {
            self.sequence = (self.sequence + 1) & 4095;
            if self.sequence == 0 {
                while timestamp <= self.last_timestamp {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                    timestamp = Self::current_ms();
                }
            }
        } else {
            self.sequence = 0;
        }
        self.last_timestamp = timestamp;
        let id: u64 =
            (((timestamp - SNOWFLAKE_EPOCH) as u64) << 22) | (self.worker_id << 12) | self.sequence;
        Ok(id.to_string())
    }
}

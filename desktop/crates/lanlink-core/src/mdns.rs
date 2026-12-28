use std::collections::HashMap;

use lanlink_protocol::{MDNS_SERVICE_TYPE, PROTOCOL_VERSION};
use mdns_sd::{ServiceDaemon, ServiceInfo};

use crate::error::{CoreError, CoreResult};

pub struct MdnsAdvertiser {
    daemon: ServiceDaemon,
    fullname: String,
}

impl MdnsAdvertiser {
    pub fn start(
        device_id: &str,
        device_name: &str,
        port: u16,
        tls_enabled: bool,
        cert_fingerprint: Option<&str>,
    ) -> CoreResult<Self> {
        let daemon = ServiceDaemon::new()
            .map_err(|e| CoreError::Internal(format!("mdns daemon init failed: {e}")))?;
        let mut props = HashMap::new();
        props.insert("v".to_string(), PROTOCOL_VERSION.to_string());
        props.insert("id".to_string(), device_id.to_string());
        props.insert("tls".to_string(), if tls_enabled { "1" } else { "0" }.to_string());
        if let Some(fp) = cert_fingerprint {
            props.insert("fp".to_string(), fp.chars().take(32).collect());
        }

        let safe_host: String = device_name
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
            .collect();
        let host_label = if safe_host.is_empty() {
            "lanlink-desktop".to_string()
        } else {
            safe_host.to_lowercase()
        };
        let host_name = format!("{host_label}.local.");
        let instance_name = format!("{device_name} ({})", &device_id[..device_id.len().min(6)]);

        let service = ServiceInfo::new(
            MDNS_SERVICE_TYPE,
            &instance_name,
            &host_name,
            "",
            port,
            props,
        )
        .map_err(|e| CoreError::Internal(format!("mdns service info error: {e}")))?
        .enable_addr_auto();

        let fullname = service.get_fullname().to_string();
        daemon
            .register(service)
            .map_err(|e| CoreError::Internal(format!("mdns register failed: {e}")))?;

        Ok(Self { daemon, fullname })
    }
}

impl Drop for MdnsAdvertiser {
    fn drop(&mut self) {
        let _ = self.daemon.unregister(&self.fullname);
        let _ = self.daemon.shutdown();
    }
}

//! `/sys/class/power_supply/BAT0/uevent` and `AC/online` → a battery reading.

use std::io;
use std::path::{Path, PathBuf};

use statsbar_core::battery::{
    AdapterInfo, BatteryIdentity, BatteryInfo, parse_ucsi_uevent, parse_uevent,
    parse_uevent_identity,
};
use statsbar_core::sysfs::parse_bool;

use crate::cpu_details::Problem;
use crate::procfile::{ProcFile, Reopening, invalid_data};

/// This laptop's supplies (roadmap requirement 5). One `uevent` read is one ACPI call, where
/// reading the attributes one by one would be ten.
const BATTERY: &str = "sys/class/power_supply/BAT0/uevent";
const ADAPTER: &str = "sys/class/power_supply/AC/online";
const UCSI_ADAPTER: &str = "sys/class/power_supply/ucsi-source-psy-USBC000:001/uevent";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BatteryReading {
    pub info: BatteryInfo,
    /// `None` when the machine has no `AC` supply.
    pub adapter_online: Option<bool>,
}

pub struct BatteryReader {
    uevent: ProcFile,
    adapter: Option<ProcFile>,
}

impl BatteryReader {
    /// Opens both files. A missing `AC` is not an error, because the battery's figures stand
    /// alone; any other failure to open it is.
    pub fn open(root: &Path) -> io::Result<BatteryReader> {
        let uevent = ProcFile::open(&root.join(BATTERY))?;
        let adapter = match ProcFile::open(&root.join(ADAPTER)) {
            Ok(file) => Some(file),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        Ok(BatteryReader { uevent, adapter })
    }

    pub fn read(&mut self) -> io::Result<BatteryReading> {
        let info = parse_uevent(self.uevent.read()?).ok_or_else(|| {
            invalid_data(
                "BAT0/uevent lacks a status or a capacity from 0 to 100, or has a malformed number",
            )
        })?;
        let adapter_online = match &mut self.adapter {
            Some(file) => Some(
                parse_bool(file.read()?)
                    .ok_or_else(|| invalid_data("AC/online is neither 0 nor 1"))?,
            ),
            None => None,
        };
        Ok(BatteryReading {
            info,
            adapter_online,
        })
    }
}

pub struct BatteryDetailsReader {
    root: PathBuf,
    identity: Option<BatteryIdentity>,
    ucsi: Reopening,
}

impl BatteryDetailsReader {
    pub fn new(root: &Path) -> BatteryDetailsReader {
        BatteryDetailsReader {
            root: root.to_owned(),
            identity: None,
            ucsi: Reopening::new(root.join(UCSI_ADAPTER)),
        }
    }

    pub fn read(&mut self) -> (BatteryIdentity, Option<AdapterInfo>, Vec<Problem>) {
        let mut problems = Vec::new();
        if self.identity.is_none() {
            match ProcFile::open(&self.root.join(BATTERY))
                .and_then(|mut file| file.read().map(parse_uevent_identity))
            {
                Ok(identity) => self.identity = Some(identity),
                Err(error) => problems.push(("battery identity", error)),
            }
        }
        let adapter = match self.ucsi.read(parse_ucsi_uevent) {
            Ok(info) => Some(info),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => {
                problems.push(("usb-c adapter", error));
                None
            }
        };
        (self.identity.clone().unwrap_or_default(), adapter, problems)
    }
}

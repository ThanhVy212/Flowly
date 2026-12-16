use uuid::Uuid;

use crate::db::{Db, meta_get, meta_set};
use crate::error::Result;

/// Default Vietnamese category tree for a fresh ledger. `scope = None` means the
/// category is shared by personal and business reports.
const DEFAULT_CATEGORIES: &[(&str, &str, &[&str])] = &[
    ("Ăn uống", "expense", &["Đi chợ", "Ăn ngoài", "Cà phê"]),
    ("Đi lại", "expense", &["Xăng xe", "Grab/Taxi", "Gửi xe"]),
    ("Nhà ở", "expense", &["Tiền nhà trọ", "Điện nước"]),
    ("Hóa đơn", "expense", &["Internet", "Điện thoại"]),
    ("Mua sắm", "expense", &[]),
    ("Sức khỏe", "expense", &[]),
    ("Giáo dục", "expense", &[]),
    ("Giải trí", "expense", &[]),
    ("Lì xì - biếu tặng", "expense", &[]),
    ("Khác", "expense", &[]),
    ("Lương", "income", &[]),
    ("Thưởng", "income", &[]),
    ("Lãi/Đầu tư", "income", &[]),
    ("Thu nhập khác", "income", &[]),
];

/// Extra categories used by the "chi phí doanh nghiệp" report. They are seeded
/// once per ledger on schema v2 so business spending does not pollute the
/// personal category picker.
const BUSINESS_CATEGORIES: &[(&str, &[&str])] = &[
    ("Thiết bị, dụng cụ", &[]),
    ("Ứng lương nhân viên", &[]),
    ("Công tác phí", &["Vé máy bay", "Khách sạn"]),
    ("Tiếp khách", &[]),
    ("Văn phòng phẩm", &[]),
    ("Dịch vụ mua ngoài", &[]),
    ("Lương nhân viên", &[]),
];

impl Db {
    pub(crate) fn ensure_seeded(&self) -> Result<()> {
        let ledger = match self.default_ledger()? {
            Some(ledger) => ledger,
            None => {
                let ledger = self.create_ledger("Cá nhân", "VND")?;
                self.set_default_ledger(ledger.id)?;
                meta_set(self.conn(), "default_ledger_id", &ledger.id.to_string())?;
                ledger
            }
        };

        if self.category_is_empty(ledger.id)? {
            let mut sort = 0;
            for (name, kind, children) in DEFAULT_CATEGORIES {
                let parent = self.create_category(ledger.id, name, kind, None, sort)?;
                sort += 10;
                for (index, child) in children.iter().enumerate() {
                    self.create_category(
                        ledger.id,
                        child,
                        kind,
                        Some(parent.id),
                        index as i64 * 10,
                    )?;
                }
            }
        }

        self.ensure_business_categories(ledger.id)?;
        Ok(())
    }

    fn ensure_business_categories(&self, ledger_id: Uuid) -> Result<()> {
        let flag = format!("seed.business_categories.{ledger_id}");
        if meta_get(self.conn(), &flag)?.is_some() {
            return Ok(());
        }

        let mut sort = 1000;
        for (name, children) in BUSINESS_CATEGORIES {
            let parent = match self.find_category(ledger_id, name)? {
                Some(existing) => existing,
                None => self.create_category_scoped(
                    ledger_id,
                    name,
                    "expense",
                    None,
                    sort,
                    Some("business"),
                )?,
            };
            sort += 10;
            for (index, child) in children.iter().enumerate() {
                if self.find_category(ledger_id, child)?.is_none() {
                    self.create_category_scoped(
                        ledger_id,
                        child,
                        "expense",
                        Some(parent.id),
                        index as i64 * 10,
                        Some("business"),
                    )?;
                }
            }
        }

        meta_set(self.conn(), &flag, "2")?;
        Ok(())
    }
}

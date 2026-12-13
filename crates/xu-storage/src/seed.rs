use crate::db::{Db, meta_set};
use crate::error::Result;

/// Default Vietnamese category tree for a fresh ledger.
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
        Ok(())
    }
}

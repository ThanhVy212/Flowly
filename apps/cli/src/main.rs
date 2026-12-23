//! `xu` — Phase 1 command line: ledger, imports, dedup, reports, backup.
//!
//! Everything is intentionally scriptable so the Tauri UI can call the same
//! crates later. Financial data is never logged; only counts and paths.

use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use clap::{Parser, Subcommand, ValueEnum};
use uuid::Uuid;

use xu_analytics::{
    account_balances, business_report, business_report_csv, cashflow, checkpoint_drift,
    monthly_scope_series, monthly_series, net_worth, top_categories,
};
use xu_categorize::{RuleInput, build_default_rules, matching_rule};
use xu_domain::account::AccountType;
use xu_domain::money::{Currency, Money, parse_rate_fraction};
use xu_domain::timeutil::now_local_date_string;
use xu_domain::transaction::{ExpenseScope, Source, Status};
use xu_domain::{OPLOG_FORMAT_VERSION, SCHEMA_VERSION};
use xu_ingest::amount::parse_amount_minor;
use xu_ingest::service::Ingestor;
use xu_ingest::statement::{StatementProfile, read_statement_file};
use xu_ingest::template::Template;
use xu_storage::{Db, Ledger, NewAccount, NewTransaction, TxnQuery};

const KEY_ENV: &str = "XU_DB_KEY";
const BACKUP_PASSWORD_ENV: &str = "XU_BACKUP_PASSWORD";

#[derive(Parser)]
#[command(
    name = "xu",
    version,
    about = "Xu — quản lý chi tiêu cá nhân (CLI giai đoạn 1)",
    long_about = None
)]
struct Cli {
    /// File DB (mặc định: %APPDATA%\xu\xu.db). Khóa đọc từ XU_DB_KEY hoặc <db>.key.
    #[arg(long, global = true)]
    db: Option<PathBuf>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Sinh khóa DB 32 byte (hex) để đặt vào XU_DB_KEY.
    Keygen {
        /// Ghi khóa vào file thay vì in ra stdout.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Tạo DB mới + danh mục tiếng Việt mặc định.
    Init,
    /// Tài khoản (ví, ngân hàng, thẻ).
    Account {
        #[command(subcommand)]
        cmd: AccountCmd,
    },
    /// Giao dịch thủ công.
    Txn {
        #[command(subcommand)]
        cmd: TxnCmd,
    },
    /// Liệt kê giao dịch chờ duyệt.
    Pending {
        #[arg(long, default_value_t = 20)]
        limit: u32,
    },
    /// Duyệt giao dịch theo id (chấp nhận tiền tố id).
    Confirm { ids: Vec<String> },
    /// Số dư từng tài khoản + thu/chi trong khoảng ngày.
    Balance {
        #[arg(long)]
        from: Option<String>,
        #[arg(long)]
        to: Option<String>,
    },
    /// Báo cáo tổng hợp.
    Report {
        #[command(subcommand)]
        cmd: ReportCmd,
    },
    /// Nhập dữ liệu.
    Import {
        #[command(subcommand)]
        cmd: ImportCmd,
    },
    /// Áp dụng luật phân loại mặc định cho giao dịch chưa có danh mục.
    Categorize {
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        from: Option<String>,
        #[arg(long)]
        to: Option<String>,
    },
    /// Đối chiếu số dư thực tế (sao kê) với số dư tính từ giao dịch.
    Checkpoint {
        #[command(subcommand)]
        cmd: CheckpointCmd,
    },
    /// Sao lưu mã hóa / kiểm tra / phục hồi.
    Backup {
        #[command(subcommand)]
        cmd: BackupCmd,
    },
    /// Kiểm tra sức khỏe DB, khóa, bản backup.
    Doctor,
    /// Đọc hóa đơn từ ảnh bằng OCR offline (Windows.Media.Ocr, hoặc gói
    /// Tesseract tiếng Việt tuỳ chọn). Không gửi ảnh lên mạng.
    Ocr {
        image: Option<PathBuf>,
        /// In JSON để máy khác đọc.
        #[arg(long)]
        json: bool,
        /// In cả văn bản OCR thô để chỉnh parser.
        #[arg(long)]
        text: bool,
        /// Liệt kê engine/ngôn ngữ OCR đang có.
        #[arg(long)]
        languages: bool,
        /// Cài gói OCR tiếng Việt (Tesseract) từ file .zip vào thư mục dữ liệu.
        #[arg(long)]
        install_pack: Option<PathBuf>,
        /// Gỡ gói OCR tiếng Việt đã cài trong thư mục dữ liệu.
        #[arg(long)]
        remove_pack: bool,
    },
    /// Phân tích tin nhắn/thông báo ngân hàng đã dán (gợi ý, không lưu).
    ParseNotification {
        /// Văn bản tin nhắn (hoặc dùng --file).
        #[arg(long, short)]
        text: Option<String>,
        #[arg(long)]
        file: Option<PathBuf>,
        #[arg(long)]
        json: bool,
        /// Tách văn bản thành nhiều tin nhắn và phân tích từng tin (cho tiền).
        #[arg(long)]
        batch: bool,
    },
}

#[derive(Subcommand)]
enum AccountCmd {
    Add {
        name: String,
        #[arg(long, value_enum, default_value = "bank")]
        r#type: AccountTypeArg,
        #[arg(long, default_value = "VND")]
        currency: String,
        /// Số dư đầu kỳ, ví dụ "1.500.000" hoặc "-45.000".
        #[arg(long, default_value = "0", allow_hyphen_values = true)]
        opening: String,
        #[arg(long)]
        opening_date: Option<String>,
        #[arg(long)]
        institution: Option<String>,
        #[arg(long)]
        last4: Option<String>,
    },
    List,
}

#[derive(Clone, Copy, ValueEnum)]
enum AccountTypeArg {
    Cash,
    Bank,
    Ewallet,
    CreditCard,
    Savings,
}

impl From<AccountTypeArg> for AccountType {
    fn from(value: AccountTypeArg) -> Self {
        match value {
            AccountTypeArg::Cash => AccountType::Cash,
            AccountTypeArg::Bank => AccountType::Bank,
            AccountTypeArg::Ewallet => AccountType::Ewallet,
            AccountTypeArg::CreditCard => AccountType::CreditCard,
            AccountTypeArg::Savings => AccountType::Savings,
        }
    }
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum ScopeArg {
    Personal,
    Business,
}

impl ScopeArg {
    fn domain(self) -> ExpenseScope {
        match self {
            Self::Personal => ExpenseScope::Personal,
            Self::Business => ExpenseScope::Business,
        }
    }
}

#[derive(Subcommand)]
enum TxnCmd {
    Add {
        /// Tên tài khoản hoặc id.
        #[arg(long)]
        account: String,
        /// Số tiền: "-45.000" là chi, "45.000" là thu.
        #[arg(long, allow_hyphen_values = true)]
        amount: String,
        #[arg(long)]
        currency: Option<String>,
        /// Tỷ giá VND cho 1 đơn vị ngoại tệ (bắt buộc khi giao dịch là USD/CNY...), ví dụ 25400 hoặc 25400,5.
        #[arg(long)]
        rate: Option<String>,
        #[arg(long)]
        date: Option<String>,
        #[arg(long)]
        note: Option<String>,
        #[arg(long)]
        category: Option<String>,
        #[arg(long)]
        source: Option<String>,
        /// Phân loại: chi tiêu cá nhân hay chi phí doanh nghiệp.
        #[arg(long, value_enum)]
        scope: Option<ScopeArg>,
        /// Nhà cung cấp / nhân viên nhận ứng lương (chỉ cho chi phí DN).
        #[arg(long)]
        party: Option<String>,
        #[arg(long)]
        invoice: Option<String>,
        /// VAT đã bao gồm trong số tiền, ví dụ "181.818".
        #[arg(long, allow_hyphen_values = true)]
        vat: Option<String>,
        /// Khoản cần hoàn ứng / xuất toán cho kế toán.
        #[arg(long)]
        reimbursable: bool,
        #[arg(long)]
        confirm: bool,
    },
    List {
        #[arg(long)]
        from: Option<String>,
        #[arg(long)]
        to: Option<String>,
        #[arg(long)]
        account: Option<String>,
        #[arg(long, value_enum)]
        scope: Option<ScopeArg>,
        #[arg(long, default_value_t = 30)]
        limit: u32,
    },
    Show {
        id: String,
    },
    /// Gán/sửa danh mục của một giao dịch.
    SetCategory {
        id: String,
        category: String,
    },
    /// Đổi phân loại cá nhân / doanh nghiệp.
    Scope {
        id: String,
        #[arg(value_enum)]
        scope: ScopeArg,
    },
    /// Xóa mềm một giao dịch (dữ liệu vẫn còn trong backup).
    Delete {
        id: String,
    },
    /// Chuyển tiền giữa hai tài khoản cùng loại tiền (không tính là chi tiêu).
    Transfer {
        #[arg(long)]
        from: String,
        #[arg(long)]
        to: String,
        #[arg(long, allow_hyphen_values = true)]
        amount: String,
        /// Tỷ giá VND cho 1 đơn vị ngoại tệ (bắt buộc khi chuyển giữa tài khoản USD/CNY).
        #[arg(long)]
        rate: Option<String>,
        #[arg(long)]
        date: Option<String>,
        #[arg(long)]
        note: Option<String>,
        #[arg(long)]
        confirm: bool,
    },
}

#[derive(Subcommand)]
enum ReportCmd {
    /// Top danh mục chi tiêu.
    Top {
        #[arg(long)]
        from: Option<String>,
        #[arg(long)]
        to: Option<String>,
        #[arg(long, default_value_t = 10)]
        limit: u32,
    },
    /// Thu/chi theo tháng.
    Monthly {
        #[arg(long)]
        from: Option<String>,
        #[arg(long)]
        to: Option<String>,
    },
    /// Cá nhân vs doanh nghiệp theo từng tháng, so cùng kỳ năm trước.
    Scope {
        #[arg(long)]
        year: Option<i32>,
    },
    /// Danh sách chi phí doanh nghiệp để gửi kế toán (CSV tuỳ chọn).
    Business {
        /// Tháng dạng YYYY-MM (mặc định tháng này).
        #[arg(long)]
        month: Option<String>,
        #[arg(long)]
        csv: Option<PathBuf>,
        /// Đánh dấu các dòng đã gửi kế toán (reported_at).
        #[arg(long)]
        mark_reported: bool,
    },
    /// Lệch số dư so với checkpoint sao kê.
    Drift,
}

#[derive(Subcommand)]
enum ImportCmd {
    /// Nhập sao kê CSV theo profile TOML (Techcombank/ACB, ...).
    Statement {
        file: PathBuf,
        #[arg(long)]
        account: String,
        #[arg(long)]
        profile: PathBuf,
        #[arg(long)]
        currency: Option<String>,
        #[arg(long)]
        confirm: bool,
        #[arg(long)]
        dry_run: bool,
        /// Áp dụng luật phân loại ngay sau khi nhập.
        #[arg(long)]
        categorize: bool,
    },
    /// Nhập một email/SMS qua template TOML.
    Message {
        file: PathBuf,
        #[arg(long)]
        account: String,
        #[arg(long)]
        template: PathBuf,
        #[arg(long)]
        sender: Option<String>,
        #[arg(long)]
        external_id: Option<String>,
        #[arg(long)]
        received_at: Option<String>,
        #[arg(long)]
        confirm: bool,
    },
    /// Hoàn tác một lần nhập.
    Undo { batch: String },
    /// Danh sách các lần nhập.
    Batches {
        #[arg(long, default_value_t = 20)]
        limit: u32,
    },
}

#[derive(Subcommand)]
enum CheckpointCmd {
    /// Ghi số dư thực tế tại một ngày (lấy từ sao kê/app ngân hàng).
    Add {
        #[arg(long)]
        account: String,
        /// Số dư thực tế, ví dụ "20.175.433".
        #[arg(long, allow_hyphen_values = true)]
        balance: String,
        /// Ngày của số dư (mặc định hôm nay).
        #[arg(long)]
        date: Option<String>,
    },
    /// Checkpoint mới nhất của từng tài khoản.
    List,
}

#[derive(Subcommand)]
enum BackupCmd {
    Create {
        file: PathBuf,
        /// Đọc mật khẩu từ stdin (một dòng). Khuyến nghị dùng XU_BACKUP_PASSWORD.
        #[arg(long)]
        password_stdin: bool,
    },
    Verify {
        file: PathBuf,
        #[arg(long)]
        password_stdin: bool,
    },
    Restore {
        file: PathBuf,
        #[arg(long)]
        password_stdin: bool,
        /// Bắt buộc: ghi đè toàn bộ dữ liệu trong DB đích.
        #[arg(long)]
        yes: bool,
    },
    /// Đọc header mà không cần mật khẩu.
    Info { file: PathBuf },
}

fn main() {
    if let Err(err) = run() {
        eprintln!("lỗi: {err:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    let db_path = resolve_db_path(cli.db.as_deref())?;

    match cli.command {
        Command::Keygen { out } => {
            let key = xu_storage::generate_key_hex();
            match out {
                Some(path) => {
                    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
                        fs::create_dir_all(parent)?;
                    }
                    fs::write(&path, format!("{key}\n"))?;
                    println!(
                        "Đã ghi khóa vào {}. Hãy sao lưu file này ở nơi an toàn.",
                        path.display()
                    );
                    println!("Mất khóa = mất dữ liệu (không có cách khôi phục).");
                }
                None => println!("{key}"),
            }
            Ok(())
        }
        Command::Init => {
            if db_path.exists() {
                bail!("DB đã tồn tại: {}", db_path.display());
            }
            let key = ensure_key_for_init(&db_path)?;
            let db = Db::open(&db_path, &key)?;
            let ledger = default_ledger(&db)?;
            println!("Đã tạo DB: {}", db_path.display());
            println!("Ledger: {} ({})", ledger.name, ledger.id);
            println!("Thiết bị: {}", db.device_id());
            match db.cipher_version()? {
                Some(version) => println!("Mã hóa: SQLCipher {version}"),
                None => println!("CẢNH BÁO: bản build dùng SQLite KHÔNG mã hóa (feature `plain`)."),
            }
            Ok(())
        }
        Command::Account { cmd } => {
            let (db, ledger) = open_ledger(&db_path)?;
            match cmd {
                AccountCmd::Add {
                    name,
                    r#type,
                    currency,
                    opening,
                    opening_date,
                    institution,
                    last4,
                } => {
                    let currency_obj = Currency::new(&currency)
                        .with_context(|| format!("mã tiền tệ không hợp lệ: {currency}"))?;
                    let opening_minor = parse_amount_minor(&opening, &currency_obj)
                        .ok_or_else(|| anyhow!("không đọc được số dư đầu kỳ: {opening}"))?;
                    let account = db.create_account(
                        ledger.id,
                        NewAccount {
                            name,
                            account_type: r#type.into(),
                            currency,
                            opening_balance_minor: opening_minor,
                            opening_date: opening_date.unwrap_or_else(now_local_date_string),
                            institution,
                            last4,
                        },
                    )?;
                    println!("Đã tạo tài khoản {} ({})", account.name, account.id);
                }
                AccountCmd::List => {
                    let accounts = db.list_accounts(ledger.id, true)?;
                    if accounts.is_empty() {
                        println!("Chưa có tài khoản. Dùng: xu account add <tên> --type bank");
                    }
                    for account in accounts {
                        let balance = db.account_balance(account.id)?;
                        println!(
                            "{:<24} {:<10} {:>16}  {}",
                            account.name,
                            account.account_type.as_str(),
                            format_minor(balance, &account.currency),
                            account.id
                        );
                    }
                }
            }
            Ok(())
        }
        Command::Txn { cmd } => {
            let (db, ledger) = open_ledger(&db_path)?;
            match cmd {
                TxnCmd::Add {
                    account,
                    amount,
                    currency,
                    rate,
                    date,
                    note,
                    category,
                    source,
                    scope,
                    party,
                    invoice,
                    vat,
                    reimbursable,
                    confirm,
                } => {
                    let account = find_account(&db, ledger.id, &account)?;
                    let currency_code = currency.unwrap_or_else(|| account.currency.clone());
                    if currency_code != account.currency && account.currency != "VND" {
                        bail!(
                            "tài khoản {} dùng {} — chỉ tài khoản VND mới nhập được ngoại tệ khác (nhận {})",
                            account.name,
                            account.currency,
                            currency_code
                        );
                    }
                    let currency_obj = Currency::new(&currency_code)
                        .with_context(|| format!("mã tiền tệ không hợp lệ: {currency_code}"))?;
                    let amount_minor = parse_amount_minor(&amount, &currency_obj)
                        .ok_or_else(|| anyhow!("không đọc được số tiền: {amount}"))?;
                    if amount_minor == 0 {
                        bail!("số tiền phải khác 0");
                    }
                    let fx_fraction = if currency_obj.code() == Currency::VND {
                        None
                    } else {
                        let raw_rate = rate.as_deref().ok_or_else(|| {
                            anyhow!(
                                "cần --rate: tỷ giá VND cho 1 {} (ví dụ 25400)",
                                currency_obj.code()
                            )
                        })?;
                        let (num, den) = parse_rate_fraction(raw_rate).ok_or_else(|| {
                            anyhow!("tỷ giá không hợp lệ: {raw_rate} — ví dụ 25400 hoặc 25400,5")
                        })?;
                        Some((num, den))
                    };
                    let date = date.unwrap_or_else(now_local_date_string);
                    let mut new = NewTransaction::new(account.id, amount_minor)
                        .currency(currency_obj.code().to_string())
                        .occurred_date(date.clone())
                        .occurred_at(format!("{date}T00:00:00.000000Z"))
                        .status(if confirm {
                            Status::Confirmed
                        } else {
                            Status::Pending
                        });
                    if let Some((num, den)) = fx_fraction {
                        new = new.fx_rate(num, den);
                    }
                    if let Some(note) = note {
                        new = new.note(note);
                    }
                    if let Some(category) = category {
                        let category = find_category(&db, ledger.id, &category)?;
                        new = new.category(category);
                    }
                    if let Some(source) = source {
                        new = new.source(source.parse::<Source>()?);
                    }
                    if let Some(scope) = scope {
                        new = new.scope(scope.domain());
                    }
                    if let Some(party) = party {
                        new = new.business_party(party);
                    }
                    if let Some(invoice) = invoice {
                        new = new.invoice_number(invoice);
                    }
                    if let Some(vat) = vat {
                        let vat_minor = parse_amount_minor(&vat, &currency_obj)
                            .ok_or_else(|| anyhow!("không đọc được VAT: {vat}"))?;
                        new = new.vat_minor(vat_minor.abs());
                    }
                    if reimbursable {
                        new = new.reimbursable(true);
                    }
                    let txn = db.create_transaction(ledger.id, new)?;
                    let converted = if txn.currency == Currency::VND {
                        String::new()
                    } else {
                        format!(" (≈ {})", format_minor(txn.base_amount_minor, "VND"))
                    };
                    println!(
                        "Đã tạo giao dịch {} — {}{} ({}){}",
                        txn.id,
                        format_minor(txn.amount_minor, &txn.currency),
                        converted,
                        txn.status.as_str(),
                        txn.scope
                            .map(|scope| format!(" [{}]", scope.as_str()))
                            .unwrap_or_default()
                    );
                }
                TxnCmd::List {
                    from,
                    to,
                    account,
                    scope,
                    limit,
                } => {
                    let account_id = match account {
                        Some(name) => Some(find_account(&db, ledger.id, &name)?.id),
                        None => None,
                    };
                    let query = TxnQuery {
                        from_date: from,
                        to_date: to,
                        account_id,
                        scope: scope.map(ScopeArg::domain),
                        limit,
                        ..Default::default()
                    };
                    let txns = db.query_transactions(ledger.id, &query)?;
                    print_transactions(&db, &txns)?;
                }
                TxnCmd::Show { id } => {
                    let txn = db
                        .get_transaction(resolve_id(&db, ledger.id, &id)?)?
                        .ok_or_else(|| anyhow!("không tìm thấy giao dịch {id}"))?;
                    println!("{:#?}", txn);
                }
                TxnCmd::SetCategory { id, category } => {
                    let id = resolve_id(&db, ledger.id, &id)?;
                    let category = find_category(&db, ledger.id, &category)?;
                    db.set_transaction_category(id, category)?;
                    println!("Đã gán danh mục cho giao dịch {id}.");
                }
                TxnCmd::Scope { id, scope } => {
                    let id = resolve_id(&db, ledger.id, &id)?;
                    db.set_transaction_scope(id, Some(scope.domain()))?;
                    println!(
                        "Đã đặt giao dịch {id} là {}.",
                        match scope {
                            ScopeArg::Personal => "cá nhân",
                            ScopeArg::Business => "doanh nghiệp",
                        }
                    );
                }
                TxnCmd::Delete { id } => {
                    let id = resolve_id(&db, ledger.id, &id)?;
                    db.soft_delete_transaction(id)?;
                    println!("Đã xóa mềm giao dịch {id}.");
                }
                TxnCmd::Transfer {
                    from,
                    to,
                    amount,
                    rate,
                    date,
                    note,
                    confirm,
                } => {
                    let from_account = find_account(&db, ledger.id, &from)?;
                    let to_account = find_account(&db, ledger.id, &to)?;
                    if from_account.id == to_account.id {
                        bail!("hai tài khoản phải khác nhau");
                    }
                    if from_account.currency != to_account.currency {
                        bail!(
                            "chuyển tiền khác loại tiền ({}/{}) chưa hỗ trợ qua CLI",
                            from_account.currency,
                            to_account.currency
                        );
                    }
                    let currency = Currency::new(&from_account.currency)?;
                    let amount_minor = parse_amount_minor(&amount, &currency)
                        .ok_or_else(|| anyhow!("không đọc được số tiền: {amount}"))?
                        .abs();
                    if amount_minor == 0 {
                        bail!("số tiền phải khác 0");
                    }
                    let fx_fraction = if currency.code() == Currency::VND {
                        None
                    } else {
                        let raw_rate = rate.as_deref().ok_or_else(|| {
                            anyhow!(
                                "cần --rate: tỷ giá VND cho 1 {} (ví dụ 25400)",
                                currency.code()
                            )
                        })?;
                        let (num, den) = parse_rate_fraction(raw_rate).ok_or_else(|| {
                            anyhow!("tỷ giá không hợp lệ: {raw_rate} — ví dụ 25400 hoặc 25400,5")
                        })?;
                        Some((num, den))
                    };
                    let date = date.unwrap_or_else(now_local_date_string);
                    let occurred_at = format!("{date}T00:00:00.000000Z");
                    let status = if confirm {
                        Status::Confirmed
                    } else {
                        Status::Pending
                    };
                    let mut out_new = NewTransaction::new(from_account.id, -amount_minor)
                        .occurred_date(date.clone())
                        .occurred_at(occurred_at.clone())
                        .status(status)
                        .note(
                            note.clone()
                                .unwrap_or_else(|| format!("Chuyển đến {}", to_account.name)),
                        );
                    let mut in_new = NewTransaction::new(to_account.id, amount_minor)
                        .occurred_date(date)
                        .occurred_at(occurred_at)
                        .status(status)
                        .note(note.unwrap_or_else(|| format!("Nhận từ {}", from_account.name)));
                    if let Some((num, den)) = fx_fraction {
                        out_new = out_new.fx_rate(num, den);
                        in_new = in_new.fx_rate(num, den);
                    }
                    let out = db.create_transaction(ledger.id, out_new)?;
                    let inn = db.create_transaction(ledger.id, in_new)?;
                    let group = db.link_transfer(out.id, inn.id, confirm)?;
                    println!(
                        "Đã tạo chuyển khoản {}: {} → {} {} (nhóm {})",
                        if confirm {
                            "đã duyệt"
                        } else {
                            "chờ duyệt"
                        },
                        from_account.name,
                        to_account.name,
                        format_minor(amount_minor, &from_account.currency),
                        group
                    );
                }
            }
            Ok(())
        }
        Command::Pending { limit } => {
            let (db, ledger) = open_ledger(&db_path)?;
            let txns = db.list_pending(ledger.id, limit)?;
            if txns.is_empty() {
                println!("Không có giao dịch chờ duyệt.");
            } else {
                print_transactions(&db, &txns)?;
                println!("\nDuyệt bằng: xu confirm <id> [id...]");
            }
            Ok(())
        }
        Command::Confirm { ids } => {
            if ids.is_empty() {
                bail!("cần ít nhất một id");
            }
            let (db, ledger) = open_ledger(&db_path)?;
            let resolved = ids
                .iter()
                .map(|id| resolve_id(&db, ledger.id, id))
                .collect::<Result<Vec<_>>>()?;
            let count = db.confirm_transactions(&resolved)?;
            println!("Đã duyệt {count} giao dịch.");
            Ok(())
        }
        Command::Balance { from, to } => {
            let (db, ledger) = open_ledger(&db_path)?;
            let (from, to) = month_range(from, to);
            let balances = account_balances(db.conn(), ledger.id)?;
            println!("Số dư (đã duyệt):");
            for balance in &balances {
                println!(
                    "  {:<24} {:>16}  ({} chờ duyệt)",
                    balance.name,
                    format_minor(balance.balance_minor, &balance.currency),
                    balance.pending_transactions
                );
            }
            let totals = net_worth(db.conn(), ledger.id)?;
            for (currency, total) in &totals {
                println!(
                    "  {:<24} {:>16}",
                    format!("Tổng {currency}"),
                    format_minor(*total, currency)
                );
            }
            let flow = cashflow(db.conn(), ledger.id, &from, &to)?;
            println!("\nDòng tiền {from} → {to}:");
            println!(
                "  Thu:  {}",
                format_minor(flow.income_minor, &flow.currency)
            );
            println!(
                "  Chi:  {}",
                format_minor(flow.expense_minor, &flow.currency)
            );
            println!("  Net:  {}", format_minor(flow.net_minor, &flow.currency));
            Ok(())
        }
        Command::Report { cmd } => {
            let (db, ledger) = open_ledger(&db_path)?;
            match cmd {
                ReportCmd::Top { from, to, limit } => {
                    let (from, to) = month_range(from, to);
                    let rows = top_categories(db.conn(), ledger.id, &from, &to, limit)?;
                    if rows.is_empty() {
                        println!("Chưa có chi tiêu trong {from} → {to}.");
                    }
                    for row in rows {
                        println!(
                            "{:<24} {:>16}  {} giao dịch",
                            row.name,
                            format_minor(row.total_minor, "VND"),
                            row.transaction_count
                        );
                    }
                }
                ReportCmd::Monthly { from, to } => {
                    let (from, to) = month_range(from, to);
                    for point in monthly_series(db.conn(), ledger.id, &from, &to)? {
                        println!(
                            "{}  thu {:>14}  chi {:>14}  net {:>14}",
                            point.month,
                            format_minor(point.income_minor, "VND"),
                            format_minor(point.expense_minor, "VND"),
                            format_minor(point.net_minor, "VND")
                        );
                    }
                }
                ReportCmd::Scope { year } => {
                    let year = year.unwrap_or_else(|| current_year());
                    let current = monthly_scope_series(
                        db.conn(),
                        ledger.id,
                        &format!("{year}-01-01"),
                        &format!("{year}-12-31"),
                    )?;
                    let previous = monthly_scope_series(
                        db.conn(),
                        ledger.id,
                        &format!("{}-01-01", year - 1),
                        &format!("{}-12-31", year - 1),
                    )?;
                    let previous_by_month: HashMap<&str, i64> = previous
                        .iter()
                        .map(|point| (&point.month[5..], point.personal_expense_minor))
                        .collect();

                    println!("Chi tiêu theo tháng — {year}");
                    println!(
                        "{:<8} {:>15} {:>15} {:>15} {:>15}  {}",
                        "Tháng",
                        "Cá nhân",
                        "Doanh nghiệp",
                        "Chưa loại",
                        "Thu nhập",
                        "CN so cùng kỳ"
                    );
                    let mut totals = [0i64; 4];
                    let mut any = false;
                    for month in 1..=12u8 {
                        let key = format!("{year}-{month:02}");
                        let Some(point) = current.iter().find(|point| point.month == key) else {
                            continue;
                        };
                        any = true;
                        totals[0] += point.personal_expense_minor;
                        totals[1] += point.business_expense_minor;
                        totals[2] += point.unclassified_expense_minor;
                        totals[3] += point.income_minor;
                        let comparison = match previous_by_month.get(&key[5..]) {
                            Some(&0) | None => "—".to_string(),
                            Some(&before) => {
                                let delta = point.personal_expense_minor - before;
                                let percent = delta as f64 * 100.0 / before as f64;
                                format!("{} ({percent:+.0}%)", format_minor(delta, "VND"))
                            }
                        };
                        println!(
                            "{:<8} {:>15} {:>15} {:>15} {:>15}  {}",
                            key,
                            format_minor(point.personal_expense_minor, "VND"),
                            format_minor(point.business_expense_minor, "VND"),
                            format_minor(point.unclassified_expense_minor, "VND"),
                            format_minor(point.income_minor, "VND"),
                            comparison
                        );
                    }
                    if !any {
                        println!("(chưa có giao dịch đã duyệt trong {year})");
                    } else {
                        println!(
                            "{:<8} {:>15} {:>15} {:>15} {:>15}",
                            "TỔNG",
                            format_minor(totals[0], "VND"),
                            format_minor(totals[1], "VND"),
                            format_minor(totals[2], "VND"),
                            format_minor(totals[3], "VND")
                        );
                    }
                }
                ReportCmd::Business {
                    month,
                    csv,
                    mark_reported,
                } => {
                    let (label, from, to) = month_bounds(month)?;
                    if mark_reported {
                        let marked = db.mark_business_reported(ledger.id, &from, &to)?;
                        println!("Đã đánh dấu {marked} giao dịch doanh nghiệp là đã gửi kế toán.");
                    }
                    let report = business_report(db.conn(), ledger.id, &from, &to)?;
                    println!(
                        "Chi phí doanh nghiệp tháng {label} — {} dòng, tổng {} (VAT {})",
                        report.row_count,
                        format_minor(report.total_minor, &report.currency),
                        format_minor(report.vat_minor, &report.currency)
                    );
                    if report.rows.is_empty() {
                        println!("(chưa có khoản chi doanh nghiệp đã duyệt)");
                    } else {
                        for row in &report.rows {
                            let original = if row.currency == report.currency {
                                String::new()
                            } else {
                                let rate = match (row.fx_rate_num, row.fx_rate_den) {
                                    (Some(num), Some(den)) => {
                                        format!(" @ 1 {} = {} VND", row.currency, format_rate(num, den))
                                    }
                                    _ => String::new(),
                                };
                                format!(
                                    " [{} ({}){}]",
                                    format_minor(row.amount_minor, &row.currency),
                                    format_minor(row.vat_minor, &row.currency),
                                    rate
                                )
                            };
                            println!(
                                "{}  {:>14}  VAT {:>12}  {:<24} {:<22} {}{}",
                                display_date(&row.occurred_date),
                                format_minor(-row.base_amount_minor, &report.currency),
                                format_minor(row.vat_base_minor, &report.currency),
                                row.category_name.as_deref().unwrap_or("(chưa phân loại)"),
                                row.business_party.as_deref().unwrap_or(""),
                                match (&row.invoice_number, row.reported_at.is_some()) {
                                    (Some(invoice), true) => format!("HĐ {invoice} · đã gửi KT"),
                                    (Some(invoice), false) => format!("HĐ {invoice}"),
                                    (None, true) => "đã gửi KT".to_string(),
                                    (None, false) => String::new(),
                                },
                                original
                            );
                        }
                        println!(
                            "Tổng hoàn ứng: {}",
                            format_minor(report.reimbursable_minor, &report.currency)
                        );
                    }
                    if let Some(path) = csv {
                        fs::write(&path, business_report_csv(&report))
                            .with_context(|| format!("không ghi được {}", path.display()))?;
                        println!("Đã ghi CSV cho kế toán: {}", path.display());
                    }
                }
                ReportCmd::Drift => {
                    let rows = checkpoint_drift(db.conn(), ledger.id)?;
                    if rows.is_empty() {
                        println!("Chưa có checkpoint sao kê.");
                    }
                    for row in rows {
                        let flag = if row.delta_minor == 0 {
                            "khớp"
                        } else {
                            "LỆCH"
                        };
                        println!(
                            "{} @ {}  checkpoint {}  tính lại {}  lệch {}  [{}]",
                            row.name,
                            row.as_of,
                            format_minor(row.checkpoint_minor, &row.currency),
                            format_minor(row.computed_minor, &row.currency),
                            format_minor(row.delta_minor, &row.currency),
                            flag
                        );
                        if row.delta_minor != 0 && !row.pending_rows.is_empty() {
                            println!(
                                "  chờ duyệt ≤ {}: {} giao dịch, tổng {}",
                                row.as_of,
                                row.pending_rows.len(),
                                format_signed_minor(row.pending_sum_minor, &row.currency)
                            );
                            for pending in &row.pending_rows {
                                println!(
                                    "    {}  {}  {}",
                                    pending.occurred_date,
                                    format_signed_minor(pending.amount_minor, &row.currency),
                                    pending.note.as_deref().unwrap_or("(không ghi chú)")
                                );
                            }
                            println!(
                                "  nếu duyệt hết, lệch còn {}",
                                format_signed_minor(
                                    row.delta_minor.saturating_add(row.pending_sum_minor),
                                    &row.currency
                                )
                            );
                        }
                        for gap in &row.gaps {
                            if row.delta_minor == 0 {
                                continue;
                            }
                            println!(
                                "  nghi thiếu dòng sao kê giữa {} và {}: thiếu {} (số dư sau GD {} → {})",
                                gap.from_date,
                                gap.to_date,
                                format_signed_minor(gap.missing_minor, &row.currency),
                                format_minor(gap.from_balance_minor, &row.currency),
                                format_minor(gap.to_balance_minor, &row.currency)
                            );
                        }
                    }
                }
            }
            Ok(())
        }
        Command::Import { cmd } => {
            let (db, ledger) = open_ledger(&db_path)?;
            match cmd {
                ImportCmd::Statement {
                    file,
                    account,
                    profile,
                    currency,
                    confirm,
                    dry_run,
                    categorize,
                } => {
                    let account = find_account(&db, ledger.id, &account)?;
                    let profile_text = fs::read_to_string(&profile)
                        .with_context(|| format!("không đọc được profile {}", profile.display()))?;
                    let profile: StatementProfile = toml::from_str(&profile_text)
                        .with_context(|| format!("profile TOML lỗi: {}", profile.display()))?;
                    let currency_code = currency.unwrap_or_else(|| account.currency.clone());
                    if currency_code != account.currency {
                        bail!(
                            "tài khoản {} dùng {}, không phải {}",
                            account.name,
                            account.currency,
                            currency_code
                        );
                    }
                    let currency = Currency::new(&currency_code)?;

                    if dry_run {
                        let read = read_statement_file(&file, &profile, &currency, account.id)?;
                        println!(
                            "Dry-run: {} dòng đọc được, {} lỗi, encoding {}",
                            read.rows.len(),
                            read.errors.len(),
                            read.detected_encoding
                        );
                        for row in read.rows.iter().take(10) {
                            println!(
                                "  dòng {}  {}  {}  {}",
                                row.line,
                                row.occurred_date,
                                format_minor(row.amount_minor, &account.currency),
                                row.description
                            );
                        }
                        for error in read.errors.iter().take(10) {
                            println!("  lỗi dòng {}: {}", error.line, error.message);
                        }
                        return Ok(());
                    }

                    let ingestor = Ingestor::new(&db);
                    let summary = ingestor.import_statement_bytes(
                        ledger.id,
                        account.id,
                        &fs::read(&file)?,
                        Some(
                            file.file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("statement.csv")
                                .to_string(),
                        ),
                        &profile,
                        &currency,
                        confirm,
                    )?;
                    println!(
                        "Đã nhập batch {}: {} mới, {} trùng bỏ qua, {} lỗi (encoding {})",
                        summary.batch_id,
                        summary.inserted,
                        summary.skipped_duplicates,
                        summary.failed,
                        summary.detected_encoding
                    );
                    for error in summary.row_errors.iter().take(10) {
                        println!("  lỗi dòng {}: {}", error.line, error.message);
                    }
                    if categorize {
                        let applied =
                            apply_default_rules_with_range(&db, ledger.id, false, None, None)?;
                        println!("Phân loại tự động: {applied} giao dịch.");
                    }
                }
                ImportCmd::Message {
                    file,
                    account,
                    template,
                    sender,
                    external_id,
                    received_at,
                    confirm,
                } => {
                    let account = find_account(&db, ledger.id, &account)?;
                    let template = Template::from_path(&template)?.compile()?;
                    if !template.sender_matches(sender.as_deref().unwrap_or("")) {
                        bail!(
                            "sender {:?} không nằm trong allowlist của template; \
                             kiểm tra lại email hoặc thêm --sender đúng",
                            sender.as_deref().unwrap_or("(không có)")
                        );
                    }
                    let payload = fs::read_to_string(&file)
                        .with_context(|| format!("không đọc được {}", file.display()))?;
                    let ingestor = Ingestor::new(&db);
                    let outcome = ingestor.process_message(
                        ledger.id,
                        account.id,
                        sender,
                        external_id,
                        &payload,
                        received_at,
                        &template,
                        &account_currency(&db, account.id)?,
                        confirm,
                    )?;
                    println!("{}", outcome.message);
                    if let Some(id) = outcome.transaction_id {
                        println!("Giao dịch: {id}");
                    }
                    if let Some(id) = outcome.raw_event_id {
                        println!("Raw event: {id}");
                    }
                }
                ImportCmd::Undo { batch } => {
                    let batch = parse_uuid_prefix(&batch)?;
                    let undone = db.undo_import_batch(batch)?;
                    println!("Đã hoàn tác {undone} giao dịch của batch {batch}.");
                }
                ImportCmd::Batches { limit } => {
                    for batch in db.list_import_batches(ledger.id, limit)? {
                        println!(
                            "{}  {:<8} {:>5} dòng  {}  {}",
                            batch.id,
                            batch.status,
                            batch.row_count,
                            batch.imported_at,
                            batch.file_name.unwrap_or_default()
                        );
                    }
                }
            }
            Ok(())
        }
        Command::Categorize { dry_run, from, to } => {
            let (db, ledger) = open_ledger(&db_path)?;
            let applied = apply_default_rules_with_range(&db, ledger.id, dry_run, from, to)?;
            if dry_run {
                println!("Dry-run: sẽ phân loại {applied} giao dịch.");
            } else {
                println!("Đã phân loại {applied} giao dịch.");
            }
            Ok(())
        }
        Command::Checkpoint { cmd } => {
            let (db, ledger) = open_ledger(&db_path)?;
            match cmd {
                CheckpointCmd::Add {
                    account,
                    balance,
                    date,
                } => {
                    let account = find_account(&db, ledger.id, &account)?;
                    let currency = Currency::new(&account.currency)
                        .context("tiền tệ tài khoản không hợp lệ")?;
                    let balance_minor = parse_amount_minor(&balance, &currency)
                        .ok_or_else(|| anyhow!("không đọc được số dư: {balance}"))?;
                    let as_of = date.unwrap_or_else(now_local_date_string);
                    let id = db.insert_checkpoint(
                        ledger.id,
                        xu_storage::NewCheckpoint {
                            account_id: account.id,
                            as_of: as_of.clone(),
                            balance_minor,
                            currency: account.currency.clone(),
                            source: "manual".into(),
                            import_batch_id: None,
                        },
                    )?;
                    println!(
                        "Đã ghi checkpoint {} cho {} @ {}: {}",
                        id,
                        account.name,
                        as_of,
                        format_minor(balance_minor, &account.currency)
                    );
                }
                CheckpointCmd::List => {
                    let mut any = false;
                    for account in db.list_accounts(ledger.id, true)? {
                        if let Some((as_of, balance_minor, currency)) =
                            db.latest_checkpoint(account.id)?
                        {
                            any = true;
                            println!(
                                "{:<24} {}  {:>16}",
                                account.name,
                                as_of,
                                format_minor(balance_minor, &currency)
                            );
                        }
                    }
                    if !any {
                        println!(
                            "Chưa có checkpoint. Dùng: xu checkpoint add --account ... --balance ..."
                        );
                    }
                }
            }
            Ok(())
        }
        Command::Backup { cmd } => {
            match cmd {
                BackupCmd::Create {
                    file,
                    password_stdin,
                } => {
                    let (db, _) = open_ledger(&db_path)?;
                    let password = backup_password(password_stdin)?;
                    let manifest = xu_backup::create_backup(&db, &password, &file)?;
                    println!("Đã tạo backup: {}", file.display());
                    println!(
                        "  {} giao dịch, {} chờ duyệt, {} bảng",
                        manifest.transaction_count,
                        manifest.pending_count,
                        manifest.tables.len()
                    );
                    for (currency, total) in &manifest.totals_minor {
                        println!("  tổng {currency}: {}", format_minor(*total, currency));
                    }
                    println!("  Mật khẩu backup KHÔNG được lưu. Mất mật khẩu = mất backup.");
                }
                BackupCmd::Verify {
                    file,
                    password_stdin,
                } => {
                    let password = backup_password(password_stdin)?;
                    let manifest = xu_backup::verify_backup(&file, &password)?;
                    println!(
                        "Backup hợp lệ: format {}, tạo lúc {}, {} giao dịch, {} bảng.",
                        xu_backup::FORMAT_VERSION,
                        manifest.created_at,
                        manifest.transaction_count,
                        manifest.tables.len()
                    );
                }
                BackupCmd::Restore {
                    file,
                    password_stdin,
                    yes,
                } => {
                    if !yes {
                        bail!(
                            "restore ghi đè toàn bộ dữ liệu trong {}. Thêm --yes nếu chắc chắn.",
                            db_path.display()
                        );
                    }
                    let password = backup_password(password_stdin)?;
                    let key = ensure_key_for_init(&db_path)?;
                    if let Some(parent) = db_path.parent().filter(|p| !p.as_os_str().is_empty()) {
                        fs::create_dir_all(parent)?;
                    }
                    let db = Db::open(&db_path, &key)?;
                    let report = xu_backup::restore_backup(&file, &password, &db)?;
                    println!(
                        "Đã phục hồi {} dòng vào {}.",
                        report.rows_inserted,
                        db_path.display()
                    );
                    match report.totals_match {
                        Some(true) => println!("Số dư khớp với manifest."),
                        Some(false) => println!(
                            "CẢNH BÁO: số dư không khớp manifest: {:?}",
                            report.computed_totals_minor
                        ),
                        None => {}
                    }
                }
                BackupCmd::Info { file } => {
                    let header = xu_backup::format::read_header(&file)?;
                    println!("file:        {}", file.display());
                    println!("format:      {}", header.format_version);
                    println!("tạo lúc:     {}", header.created_at);
                    println!("app:         {}", header.app_version);
                    println!("schema:      {}", header.schema_version);
                    println!(
                        "kdf:         {} m={}KiB t={} p={}",
                        header.kdf.algorithm,
                        header.kdf.memory_kib,
                        header.kdf.iterations,
                        header.kdf.parallelism
                    );
                    println!("cipher:      {}", header.cipher.algorithm);
                    println!("payload:     {} bytes", header.payload_len);
                    println!("giao dịch:   {}", header.manifest.transaction_count);
                }
            }
            Ok(())
        }
        Command::Ocr {
            image,
            json,
            text,
            languages,
            install_pack,
            remove_pack,
        } => {
            if let Some(zip) = install_pack {
                let status = xu_ocr::tesseract::install_from_zip(&zip)?;
                println!("Đã cài gói OCR tiếng Việt.");
                print_ocr_status(&status);
                return Ok(());
            }
            if remove_pack {
                let removed = xu_ocr::tesseract::remove_pack()?;
                println!(
                    "{}",
                    if removed {
                        "Đã gỡ gói OCR tiếng Việt khỏi thư mục dữ liệu."
                    } else {
                        "Không có gói OCR nào trong thư mục dữ liệu."
                    }
                );
                print_ocr_status(&xu_ocr::ocr_status());
                return Ok(());
            }
            if languages {
                print_ocr_status(&xu_ocr::ocr_status());
                return Ok(());
            }
            let image =
                image.ok_or_else(|| anyhow!("thiếu đường dẫn ảnh (hoặc dùng --languages)"))?;
            let fields = xu_ocr::read_receipt(&image)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&fields)?);
            } else {
                println!("Ảnh:        {}", image.display());
                if let Some(language) = &fields.engine_language {
                    println!("OCR:        {language}");
                }
                println!(
                    "Người bán:  {}",
                    fields.seller.as_deref().unwrap_or("(không đọc được)")
                );
                println!(
                    "Ngày:       {}",
                    fields.date.as_deref().unwrap_or("(không đọc được)")
                );
                println!(
                    "Số hóa đơn: {}",
                    fields.invoice_number.as_deref().unwrap_or("—")
                );
                match fields.total_minor {
                    Some(total) => {
                        println!("Tổng:       {}", format_minor(total, &fields.currency))
                    }
                    None => println!("Tổng:       (không đọc được)"),
                }
                match fields.vat_minor {
                    Some(vat) => println!("VAT:        {}", format_minor(vat, &fields.currency)),
                    None => println!("VAT:        —"),
                }
                for warning in &fields.warnings {
                    println!("Lưu ý:      {warning}");
                }
                if text {
                    println!("--- văn bản OCR ---");
                    println!("{}", fields.raw_text);
                }
            }
            Ok(())
        }
        Command::ParseNotification {
            text,
            file,
            json,
            batch,
        } => {
            let raw = match (text, file) {
                (Some(text), None) => text,
                (None, Some(path)) => fs::read_to_string(&path)
                    .with_context(|| format!("không đọc được {}", path.display()))?,
                (Some(_), Some(_)) => bail!("chọn một trong hai: --text hoặc --file"),
                (None, None) => bail!("cần --text \"...\" hoặc --file <path>"),
            };
            if batch {
                let items = xu_ingest::parse_notifications(&raw);
                if json {
                    println!("{}", serde_json::to_string_pretty(&items)?);
                } else {
                    let parsed_count = items.iter().filter(|item| item.parsed.is_some()).count();
                    println!(
                        "{} tin: {} phân tích được, {} bỏ qua",
                        items.len(),
                        parsed_count,
                        items.len() - parsed_count
                    );
                    for item in &items {
                        match (&item.parsed, &item.error) {
                            (Some(parsed), _) => {
                                println!(
                                    "  dòng {}: {}  {}  {}  {}",
                                    item.line,
                                    format_minor(parsed.amount_minor, Currency::VND),
                                    parsed.occurred_date.as_deref().unwrap_or("(không ngày)"),
                                    parsed.note,
                                    parsed
                                        .last4
                                        .as_deref()
                                        .map(|last4| format!("…{last4}"))
                                        .unwrap_or_default()
                                );
                                for warning in &parsed.warnings {
                                    if warning.contains("nhiều số tiền")
                                        || warning.contains("tạm tính")
                                    {
                                        println!("    lưu ý: {warning}");
                                    }
                                }
                            }
                            (None, error) => {
                                println!(
                                    "  dòng {}: BỎ QUA — {} — {}",
                                    item.line,
                                    error.as_deref().unwrap_or("không rõ"),
                                    item.raw
                                );
                            }
                        }
                    }
                }
                return Ok(());
            }
            let parsed = xu_ingest::parse_notification(&raw)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&parsed)?);
            } else {
                println!(
                    "Số tiền:   {}",
                    format_minor(parsed.amount_minor, Currency::VND)
                );
                println!(
                    "Chiều:     {}",
                    match parsed.direction {
                        xu_ingest::template::Direction::Out => "chi (out)",
                        xu_ingest::template::Direction::In => "thu (in)",
                    }
                );
                println!(
                    "Ngày:      {}",
                    parsed.occurred_date.as_deref().unwrap_or("(không thấy)")
                );
                println!(
                    "Tài khoản: {}",
                    parsed
                        .last4
                        .as_deref()
                        .map(|last4| format!("…{last4}"))
                        .unwrap_or_else(|| "—".to_string())
                );
                println!("Nội dung:  {}", parsed.note);
                if let Some(balance) = parsed.balance_after_minor {
                    println!("Số dư:     {}", format_minor(balance, Currency::VND));
                }
                for warning in &parsed.warnings {
                    println!("Lưu ý:     {warning}");
                }
            }
            Ok(())
        }
        Command::Doctor => {
            let key = load_key(&db_path)?;
            let db = Db::open(&db_path, &key)?;
            let ledger = default_ledger(&db)?;
            println!("DB:           {}", db_path.display());
            println!("Thiết bị:     {}", db.device_id());
            println!(
                "Schema:       {} (oplog format {})",
                SCHEMA_VERSION, OPLOG_FORMAT_VERSION
            );
            println!("user_version: {}", db.schema_version()?);
            println!("integrity:    {}", db.integrity_check()?);
            match db.cipher_version()? {
                Some(version) => println!("mã hóa:       SQLCipher {version}"),
                None => println!("mã hóa:       KHÔNG (feature `plain` — chỉ dùng để dev)"),
            }
            println!("op_log:       {} bản ghi", db.op_count()?);
            println!("accounts:     {}", db.list_accounts(ledger.id, true)?.len());
            println!("chờ duyệt:    {}", db.pending_count(ledger.id)?);
            println!("raw events:   {}", db.raw_event_count(ledger.id)?);
            match xu_backup::backup_is_stale(&db, 7) {
                Ok(true) => println!("backup:       CẢNH BÁO: chưa có hoặc cũ hơn 7 ngày"),
                Ok(false) => println!("backup:       trong 7 ngày"),
                Err(err) => println!("backup:       không kiểm tra được: {err}"),
            }
            if let Some(size) = fs::metadata(&db_path).ok().map(|m| m.len()) {
                println!("kích thước:   {:.1} KB", size as f64 / 1024.0);
            }
            Ok(())
        }
    }
}

fn resolve_db_path(explicit: Option<&Path>) -> Result<PathBuf> {
    if let Some(path) = explicit {
        return Ok(path.to_path_buf());
    }
    if let Ok(value) = env::var("XU_DB") {
        return Ok(PathBuf::from(value));
    }
    let base = dirs::data_dir().ok_or_else(|| anyhow!("không xác định được thư mục dữ liệu"))?;
    Ok(base.join("xu").join("xu.db"))
}

fn load_key(db_path: &Path) -> Result<String> {
    if let Ok(key) = env::var(KEY_ENV) {
        return validate_key(key.trim());
    }
    let key_path = key_file(db_path);
    if let Ok(text) = fs::read_to_string(&key_path) {
        return validate_key(text.trim());
    }
    bail!(
        "chưa có khóa DB. Đặt {KEY_ENV} hoặc tạo {} bằng: xu keygen --out {}",
        key_path.display(),
        key_path.display()
    )
}

fn ensure_key_for_init(db_path: &Path) -> Result<String> {
    if let Ok(key) = env::var(KEY_ENV) {
        return validate_key(key.trim());
    }
    let key_path = key_file(db_path);
    if let Ok(text) = fs::read_to_string(&key_path) {
        return validate_key(text.trim());
    }
    if let Some(parent) = key_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    let key = xu_storage::generate_key_hex();
    fs::write(&key_path, format!("{key}\n"))?;
    println!(
        "Đã sinh khóa mới và lưu tại {} — hãy sao lưu file này!",
        key_path.display()
    );
    Ok(key)
}

fn key_file(db_path: &Path) -> PathBuf {
    db_path.with_extension("key")
}

fn validate_key(key: &str) -> Result<String> {
    if key.len() != xu_storage::KEY_HEX_LEN || !key.chars().all(|c| c.is_ascii_hexdigit()) {
        bail!("khóa DB phải là {} ký tự hex", xu_storage::KEY_HEX_LEN);
    }
    Ok(key.to_ascii_lowercase())
}

fn open_ledger(path: &Path) -> Result<(Db, Ledger)> {
    if !path.exists() {
        bail!(
            "không thấy DB {}. Tạo bằng: xu --db {} init",
            path.display(),
            path.display()
        );
    }
    let key = load_key(path)?;
    let db = Db::open(path, &key)?;
    let ledger = default_ledger(&db)?;
    Ok((db, ledger))
}

fn default_ledger(db: &Db) -> Result<Ledger> {
    db.default_ledger()?
        .ok_or_else(|| anyhow!("DB chưa có ledger; chạy `xu init`"))
}

fn find_account(db: &Db, ledger_id: Uuid, needle: &str) -> Result<xu_storage::Account> {
    let accounts = db.list_accounts(ledger_id, true)?;
    let lower = needle.to_lowercase();
    accounts
        .iter()
        .find(|account| account.name.to_lowercase() == lower)
        .or_else(|| {
            accounts
                .iter()
                .find(|account| account.id.to_string().starts_with(&lower))
        })
        .cloned()
        .ok_or_else(|| {
            anyhow!(
                "không thấy tài khoản {needle:?}. Có: {:?}",
                accounts.iter().map(|a| &a.name).collect::<Vec<_>>()
            )
        })
}

fn account_currency(db: &Db, account_id: Uuid) -> Result<Currency> {
    let account = db
        .get_account(account_id)?
        .ok_or_else(|| anyhow!("không thấy tài khoản {account_id}"))?;
    Ok(Currency::new(&account.currency)?)
}

fn find_category(db: &Db, ledger_id: Uuid, needle: &str) -> Result<Uuid> {
    if let Some(category) = db.find_category(ledger_id, needle)? {
        return Ok(category.id);
    }
    let lower = needle.to_lowercase();
    db.list_categories(ledger_id)?
        .into_iter()
        .find(|category| category.name.to_lowercase() == lower)
        .map(|category| category.id)
        .ok_or_else(|| anyhow!("không thấy danh mục {needle:?}"))
}

fn resolve_id(db: &Db, ledger_id: Uuid, prefix: &str) -> Result<Uuid> {
    let txns = db.query_transactions(
        ledger_id,
        &TxnQuery {
            limit: 10_000,
            ..Default::default()
        },
    )?;
    let matches: Vec<_> = txns
        .iter()
        .filter(|txn| txn.id.to_string().starts_with(&prefix.to_lowercase()))
        .collect();
    match matches.as_slice() {
        [txn] => Ok(txn.id),
        [] => bail!("không thấy giao dịch với id bắt đầu bằng {prefix:?}"),
        _ => bail!("id {prefix:?} khớp nhiều giao dịch; dùng nhiều ký tự hơn"),
    }
}

fn parse_uuid_prefix(prefix: &str) -> Result<Uuid> {
    Uuid::parse_str(prefix).or_else(|_| {
        // Allow short batch ids by padding with zeros is unsafe; require a full id.
        Err(anyhow!("cần id đầy đủ (UUID), nhận được {prefix:?}"))
    })
}

fn print_transactions(db: &Db, txns: &[xu_domain::transaction::Transaction]) -> Result<()> {
    let accounts: HashMap<Uuid, String> = db
        .list_ledgers()?
        .into_iter()
        .flat_map(|ledger| db.list_accounts(ledger.id, true).unwrap_or_default())
        .map(|account| (account.id, account.name))
        .collect();
    if txns.is_empty() {
        println!("(không có giao dịch)");
        return Ok(());
    }
    for txn in txns {
        let note = txn
            .note
            .as_deref()
            .unwrap_or("")
            .chars()
            .take(42)
            .collect::<String>();
        let flag = match (txn.merged_into_id, txn.suspected_duplicate_of) {
            (Some(_), _) => " [đã gộp]",
            (_, Some(_)) => " [nghi trùng]",
            _ => "",
        };
        let original = if txn.currency == Currency::VND {
            format_minor(txn.amount_minor, &txn.currency)
        } else {
            format!(
                "{} (≈ {})",
                format_minor(txn.amount_minor, &txn.currency),
                format_minor(txn.base_amount_minor, "VND")
            )
        };
        println!(
            "{}  {:<8} {:<22} {:<10} {:<9} {}{}",
            txn.id,
            txn.occurred_date,
            original,
            accounts
                .get(&txn.account_id)
                .cloned()
                .unwrap_or_else(|| "?".into()),
            txn.status.as_str(),
            note,
            flag
        );
    }
    Ok(())
}

fn format_rate(num: i64, den: i64) -> String {
    if den == 0 {
        return format!("{num}/{den}");
    }
    if num % den == 0 {
        return (num / den).to_string();
    }
    let mut value = format!("{}.", num / den);
    let mut rem = num % den;
    for _ in 0..6 {
        rem *= 10;
        value.push_str(&(rem / den).to_string());
        rem %= den;
        if rem == 0 {
            break;
        }
    }
    value
}

fn format_minor(minor: i64, currency: &str) -> String {
    match Currency::new(currency) {
        Ok(currency) => Money::new(minor, currency).display(),
        Err(_) => format!("{minor} {currency}"),
    }
}

fn format_signed_minor(minor: i64, currency: &str) -> String {
    let text = format_minor(minor.abs(), currency);
    if minor < 0 {
        format!("-{text}")
    } else if minor > 0 {
        format!("+{text}")
    } else {
        text
    }
}

fn print_ocr_status(status: &xu_ocr::tesseract::OcrStatus) {
    if status.windows_languages.is_empty() {
        println!("Windows OCR: chưa có ngôn ngữ nào.");
    } else {
        println!("Windows OCR: {}", status.windows_languages.join(", "));
    }
    match &status.tesseract {
        Some(tesseract) => println!(
            "Tesseract:   {} tại {} — ngôn ngữ: {}{}",
            tesseract.version,
            tesseract.dir,
            tesseract.languages.join(", "),
            if tesseract.has_vietnamese {
                " (có tiếng Việt)"
            } else {
                " (THIẾU vie.traineddata)"
            }
        ),
        None => println!(
            "Tesseract:   chưa cài (tuỳ chọn). Tải gói rồi cài bằng \
             `xu ocr --install-pack <file.zip>` hoặc màn Cài đặt trong app."
        ),
    }
    if let Some(installed) = &status.installed_pack {
        println!(
            "Gói đã cài:  {} ({})",
            installed.zip_name,
            installed.catalog_id.as_deref().unwrap_or("gói tự tạo")
        );
    }
    if !status.library_dir.is_empty() {
        println!("Thư viện:    {}", status.library_dir);
    }
    for entry in &status.catalog {
        let state = match entry.status.as_str() {
            "active" => "đang dùng",
            "available" => "có sẵn trong thư viện",
            "invalid" => "file không hợp lệ",
            _ => "chưa có file",
        };
        println!(
            "  - {} [{}] — {}, {} · {} ({state})",
            entry.name, entry.id, entry.license, entry.approx_size, entry.source
        );
    }
    for pack in &status.library {
        let state = if pack.installed {
            "đang cài".to_string()
        } else if pack.valid {
            "cài được".to_string()
        } else {
            format!("lỗi: {}", pack.problem.as_deref().unwrap_or("không hợp lệ"))
        };
        println!(
            "  · {} ({} KB, {}) — {state}",
            pack.file_name,
            (pack.byte_size / 1024).max(1),
            if pack.languages.is_empty() {
                "không rõ ngôn ngữ".to_string()
            } else {
                pack.languages.join(", ")
            }
        );
    }
    if status.active == "tesseract" {
        println!(
            "Đang dùng:   {} — đọc được dấu tiếng Việt.",
            status.active_language.as_deref().unwrap_or("Tesseract")
        );
    } else {
        println!(
            "Đang dùng:   Windows OCR ({}) — dấu tiếng Việt có thể sai.",
            status.active_language.as_deref().unwrap_or("en-US")
        );
        println!("Xem docs/ocr-pack.md để cài gói OCR tiếng Việt (Tesseract) tuỳ chọn.");
    }
}

fn month_range(from: Option<String>, to: Option<String>) -> (String, String) {
    let today = now_local_date_string();
    let default_from = format!("{}-01", &today[..7]);
    (from.unwrap_or(default_from), to.unwrap_or(today))
}

fn current_year() -> i32 {
    now_local_date_string()[..4].parse().unwrap_or(2026)
}

/// `(YYYY-MM, first day, last day)` for a month argument; defaults to this month.
fn month_bounds(month: Option<String>) -> Result<(String, String, String)> {
    let label = month.unwrap_or_else(|| now_local_date_string()[..7].to_string());
    let mut parts = label.split('-');
    let year: i32 = parts
        .next()
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| anyhow!("tháng phải có dạng YYYY-MM: {label}"))?;
    let month: u8 = parts
        .next()
        .and_then(|value| value.parse().ok())
        .filter(|month| (1..=12).contains(month))
        .ok_or_else(|| anyhow!("tháng phải có dạng YYYY-MM: {label}"))?;
    if parts.next().is_some() || !(1900..=2200).contains(&year) {
        bail!("tháng phải có dạng YYYY-MM: {label}");
    }
    Ok((
        label.clone(),
        format!("{label}-01"),
        format!("{label}-{:02}", days_in_month(year, month)),
    ))
}

fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        _ => 30,
    }
}

fn display_date(iso: &str) -> String {
    if iso.len() >= 10 {
        format!("{}/{}/{}", &iso[8..10], &iso[5..7], &iso[..4])
    } else {
        iso.to_string()
    }
}

fn apply_default_rules_with_range(
    db: &Db,
    ledger_id: Uuid,
    dry_run: bool,
    from: Option<String>,
    to: Option<String>,
) -> Result<usize> {
    let rules = build_default_rules(|name| {
        db.find_category(ledger_id, name)
            .ok()
            .flatten()
            .map(|c| c.id)
    });
    if rules.is_empty() {
        bail!("không tìm thấy danh mục mặc định; DB đã được seed chưa?");
    }
    let query = TxnQuery {
        from_date: from,
        to_date: to,
        limit: 100_000,
        ..Default::default()
    };
    let txns = db.query_transactions(ledger_id, &query)?;
    let mut applied = 0;
    for txn in txns {
        if txn.category_id.is_some() || txn.amount_minor >= 0 {
            continue;
        }
        let note = txn.note.as_deref().unwrap_or("");
        let input = RuleInput::new(note, txn.amount_minor);
        if let Some(rule) = matching_rule(&rules, &input) {
            if !dry_run {
                db.set_transaction_category(txn.id, rule.category_id)?;
            }
            applied += 1;
        }
    }
    Ok(applied)
}

fn backup_password(password_stdin: bool) -> Result<String> {
    if password_stdin {
        let mut password = String::new();
        std::io::stdin().read_line(&mut password)?;
        let password = password.trim_end_matches(['\r', '\n']).to_string();
        if password.is_empty() {
            bail!("mật khẩu rỗng");
        }
        return Ok(password);
    }
    match env::var(BACKUP_PASSWORD_ENV) {
        Ok(password) if !password.is_empty() => Ok(password),
        _ => bail!(
            "đặt biến môi trường {BACKUP_PASSWORD_ENV} hoặc dùng --password-stdin \
             (không truyền mật khẩu qua tham số dòng lệnh)"
        ),
    }
}

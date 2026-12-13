//! The words of the dashboard, and the language it answers in.
//!
//! The dashboard is the human side of the service, so its text is presentation: it lives
//! with the HTTP adapter, and the domain keeps its rules without a word of them. Every
//! page speaks English and Simplified Chinese, and the catalog holds both languages in the
//! fields of one type, so a message cannot exist in one language only.
//!
//! The language of a request is the one the operator chose on a page, remembered in a
//! cookie. Without a choice, the browser asks for a language with `Accept-Language`, and a
//! request that asks for neither is answered in English.

use std::borrow::Borrow;
use std::fmt::Display;

use axum::http::{header, HeaderMap};

/// The name of the cookie that remembers the language the operator chose.
pub const LANGUAGE_COOKIE: &str = "tracker_language";

/// The language a page is written in.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Language {
    /// English.
    English,
    /// Simplified Chinese.
    Chinese,
}

impl Language {
    /// The code of the language, as the cookie and the switch name it.
    pub fn code(self) -> &'static str {
        match self {
            Language::English => "en",
            Language::Chinese => "zh",
        }
    }

    /// The value of the `lang` attribute of a page.
    pub fn html(self) -> &'static str {
        match self {
            Language::English => "en",
            Language::Chinese => "zh-Hans",
        }
    }

    /// The language of a code of the switch, if the code names one.
    pub fn from_code(code: &str) -> Option<Language> {
        match code.trim().to_ascii_lowercase().as_str() {
            "en" => Some(Language::English),
            "zh" => Some(Language::Chinese),
            _ => None,
        }
    }

    /// The language a browser asks for, out of its `Accept-Language` header.
    ///
    /// A tag names its language with the first subtag, so `zh-CN` and `zh-Hans` both ask
    /// for Chinese. A tag of another language is left out, and so is one that a browser
    /// marks as not acceptable with `q=0`.
    pub fn from_accept_language(value: &str) -> Option<Language> {
        let mut best: Option<(f32, Language)> = None;
        for part in value.split(',') {
            let mut fields = part.split(';');
            let tag = fields.next().unwrap_or_default().trim();
            let weight = fields
                .find_map(|field| {
                    field
                        .trim()
                        .strip_prefix("q=")
                        .and_then(|value| value.parse::<f32>().ok())
                })
                .unwrap_or(1.0);
            if weight <= 0.0 {
                continue;
            }
            let language = match tag
                .split('-')
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase()
                .as_str()
            {
                "en" => Some(Language::English),
                "zh" => Some(Language::Chinese),
                _ => None,
            };
            if let Some(language) = language {
                if best.is_none_or(|(best_weight, _)| weight > best_weight) {
                    best = Some((weight, language));
                }
            }
        }
        best.map(|(_, language)| language)
    }
}

/// The language of one request, and the words of that language.
///
/// A page takes these three values and carries them into its template, so every page of
/// the dashboard names its language and offers the switch. They travel as one value because
/// they are decided together.
#[derive(Clone, Copy)]
pub struct Words {
    /// The language of the page.
    pub language: Language,
    /// The words of the language.
    pub text: &'static Text,
    /// The value of the `lang` attribute of the page.
    pub html_lang: &'static str,
    /// The choice of the operator: `auto`, `en` or `zh`.
    pub choice: &'static str,
}

/// Reads the language of a request and the words that go with it.
///
/// The choice of the operator wins over the browser, because a chosen language is what the
/// operator looks for on the next page as well. A cookie that names no language is ignored.
pub fn of(headers: &HeaderMap) -> Words {
    let chosen =
        cookie_value(headers, LANGUAGE_COOKIE).and_then(|value| Language::from_code(&value));
    let language = chosen
        .or_else(|| {
            header_value(headers, header::ACCEPT_LANGUAGE)
                .as_deref()
                .and_then(Language::from_accept_language)
        })
        .unwrap_or(Language::English);
    Words {
        language,
        text: match language {
            Language::English => &ENGLISH,
            Language::Chinese => &CHINESE,
        },
        html_lang: language.html(),
        choice: chosen.map(Language::code).unwrap_or("auto"),
    }
}

/// The cookie that remembers a choice, or clears it when the browser decides again.
pub fn language_cookie(choice: &str) -> String {
    match Language::from_code(choice) {
        Some(language) => format!(
            "{LANGUAGE_COOKIE}={}; SameSite=Lax; Path=/dashboard; Max-Age=31536000",
            language.code()
        ),
        None => format!("{LANGUAGE_COOKIE}=; SameSite=Lax; Path=/dashboard; Max-Age=0"),
    }
}

/// The words of every page, in one language.
///
/// The fields of this type are the words that stand alone, and its methods are the
/// sentences that carry a value. Both catalogs fill every field, so a message that exists
/// in English has its Chinese as well.
pub struct Text {
    /// The language of these words.
    pub language: Language,
    /// The name of the application.
    pub app_name: &'static str,
    /// The link that skips the navigation.
    pub skip_to_content: &'static str,
    /// The name of the navigation of the dashboard.
    pub dashboard_nav: &'static str,
    /// The navigation link to the checkpoints that wait.
    pub pending_reviews: &'static str,
    /// The navigation link to the trends.
    pub trends: &'static str,
    /// The navigation link to the pairing.
    pub pair_a_phone: &'static str,
    /// The name of the switch of the language.
    pub language_nav: &'static str,
    /// The switch that follows the browser.
    pub language_auto: &'static str,
    /// The switch to English.
    pub language_english: &'static str,
    /// The switch to Chinese.
    pub language_chinese: &'static str,
    /// The title of the sign-in page.
    pub title_sign_in: &'static str,
    /// The title of the pending list.
    pub title_pending: &'static str,
    /// The title of the page of a checkpoint.
    pub title_checkpoint: &'static str,
    /// The title of the page that confirms a discard.
    pub title_discard: &'static str,
    /// The title of the pairing page.
    pub title_pairing: &'static str,
    /// The title of the trends.
    pub title_trends: &'static str,
    /// The title of the page of a failure.
    pub title_error: &'static str,
    /// The label of the operator name.
    pub operator_name: &'static str,
    /// The label of the password.
    pub password: &'static str,
    /// The button that signs in.
    pub sign_in: &'static str,
    /// The link back to the pending list.
    pub back_to_reviews: &'static str,
    /// The heading of the list of the checkpoints that wait.
    pub pending_heading: &'static str,
    /// The label of the start of a range.
    pub from: &'static str,
    /// The label of the end of a range.
    pub through: &'static str,
    /// The button that applies a range.
    pub show_range: &'static str,
    /// The column of the tracking date.
    pub tracking_date: &'static str,
    /// The column of the checkpoint.
    pub checkpoint: &'static str,
    /// The column of the versions that wait.
    pub versions_waiting: &'static str,
    /// The column of the review.
    pub review: &'static str,
    /// The link that opens a review.
    pub open_review: &'static str,
    /// The label of the state of a checkpoint.
    pub state: &'static str,
    /// The label of the review version.
    pub review_version: &'static str,
    /// The label of the source of an accepted reading.
    pub source: &'static str,
    /// The heading of the versions of a checkpoint.
    pub versions_heading: &'static str,
    /// The paragraph that explains the comparison.
    pub versions_note: &'static str,
    /// The note of a checkpoint that received no reading.
    pub no_reading_arrived: &'static str,
    /// The column of the fields of a reading.
    pub the_field: &'static str,
    /// The badge of the version that a decision kept.
    pub kept: &'static str,
    /// The badge of a version that arrived after the last decision.
    pub arrived_later: &'static str,
    /// The choice of the version that is right.
    pub keep_this_version: &'static str,
    /// The note of a field the versions disagree on.
    pub versions_disagree: &'static str,
    /// The hint that explains how to keep a version.
    pub pick_hint: &'static str,
    /// The button that keeps the chosen version.
    pub keep_chosen: &'static str,
    /// The heading of the other decisions.
    pub other_decisions: &'static str,
    /// The heading of the form of a replacement.
    pub enter_replacement: &'static str,
    /// The label of the saturation of a replacement.
    pub spo2_in_percent: &'static str,
    /// The label of the heart rate of a replacement.
    pub heart_rate_in_bpm: &'static str,
    /// The label of the moment of a replacement.
    pub measured_at_label: &'static str,
    /// The label of the time zone of a replacement.
    pub zone_of_measurement: &'static str,
    /// The button that enters a replacement.
    pub enter_the_replacement: &'static str,
    /// The heading of the discard.
    pub discard_readings: &'static str,
    /// The note that explains a discard.
    pub discard_note: &'static str,
    /// The link to the page that confirms a discard.
    pub see_discard: &'static str,
    /// The heading of the history of a checkpoint.
    pub history: &'static str,
    /// The note of a checkpoint without a decision.
    pub no_decision_yet: &'static str,
    /// The heading of the readings that were discarded.
    pub discarded_readings: &'static str,
    /// The caption of the readings that were discarded.
    pub discarded_caption: &'static str,
    /// The column of the moment of a measurement.
    pub measured_at: &'static str,
    /// The column of the heart rate.
    pub heart_rate: &'static str,
    /// The unit of a heart rate.
    pub bpm_unit: &'static str,
    /// The column of the saturation.
    pub saturation: &'static str,
    /// The note that explains what a discard does.
    pub discard_warning: &'static str,
    /// The link back from a discard.
    pub back_without_discarding: &'static str,
    /// The heading of the range of the trends.
    pub the_range: &'static str,
    /// The option of every checkpoint of the filter.
    pub every_checkpoint: &'static str,
    /// The heading of the graphs.
    pub the_graphs: &'static str,
    /// The note that explains the graphs.
    pub graphs_note: &'static str,
    /// The description of the graph of the saturation.
    pub saturation_of_range: &'static str,
    /// The description of the graph of the heart rate.
    pub heart_rate_of_range: &'static str,
    /// The text of a canvas that a browser cannot draw.
    pub chart_fallback: &'static str,
    /// The heading of the values of the trends.
    pub the_values: &'static str,
    /// The caption of the values of the trends.
    pub values_caption: &'static str,
    /// The button that applies the filter of the values.
    pub filter_values: &'static str,
    /// The link to the page of the values before this one.
    pub page_previous: &'static str,
    /// The link to the page of the values after this one.
    pub page_next: &'static str,
    /// The description of the navigation of the values.
    pub values_pages: &'static str,
    /// The note of a range of the values without a checkpoint.
    pub values_empty: &'static str,
    /// The heading of the pairing.
    pub pairing_heading: &'static str,
    /// The paragraph that explains the pairing.
    pub pairing_note: &'static str,
    /// The text of a browser that runs no script.
    pub pairing_noscript: &'static str,
    /// The label of the address of the backend.
    pub address_of_backend: &'static str,
    /// The label of the fingerprint of the key.
    pub key_fingerprint: &'static str,
    /// The label of the expiry of the code.
    pub code_expires_at: &'static str,
    /// The link that asks for a new code.
    pub new_code: &'static str,
    /// The description of the drawn code.
    pub qr_alt: &'static str,
    /// The state of a checkpoint without a reading.
    pub status_missing: &'static str,
    /// The state of an accepted checkpoint.
    pub status_accepted: &'static str,
    /// The state of a checkpoint that waits.
    pub status_needs_review: &'static str,
    /// The state of a discarded checkpoint.
    pub status_discarded: &'static str,
    /// The source of a reading that a phone sent.
    pub source_of_phone: &'static str,
    /// The source of a reading that the operator entered.
    pub source_manual: &'static str,
    /// The source of the reading of a checkpoint that waits.
    pub source_phone_short: &'static str,
    /// The name of the morning checkpoint.
    pub checkpoint_morning_quiet: &'static str,
    /// The name of the midday checkpoint.
    pub checkpoint_lunchtime: &'static str,
    /// The name of the checkpoint after movement.
    pub checkpoint_movement: &'static str,
    /// The name of the checkpoint before sleep.
    pub checkpoint_sleep_time: &'static str,
    /// The action of keeping one reading.
    pub action_kept_one: &'static str,
    /// The action of discarding every reading.
    pub action_discarded_all: &'static str,
    /// The action of entering a replacement.
    pub action_replacement: &'static str,
    /// The state of an accepted reading in the trends.
    pub outcome_accepted: &'static str,
    /// The state of a checkpoint that waits in the trends.
    pub outcome_waiting: &'static str,
    /// The state of a discarded checkpoint in the trends.
    pub outcome_discarded: &'static str,
    /// The state of a checkpoint without a reading in the trends.
    pub outcome_missing: &'static str,
    /// The row of the saturation.
    pub field_saturation: &'static str,
    /// The row of the heart rate.
    pub field_heart_rate: &'static str,
    /// The row of the moment of the measurement.
    pub field_measured_at: &'static str,
    /// The row of the moment a reading arrived.
    pub field_received_at: &'static str,
    /// The row of the revision.
    pub field_revision: &'static str,
    /// The note of a sign-in form that is not readable.
    pub sign_in_form_unreadable: &'static str,
    /// The note of a dashboard without an operator credential.
    pub dashboard_closed: &'static str,
    /// The note of a sign-in with an unknown operator.
    pub operator_unknown: &'static str,
    /// The note of a wrong password.
    pub password_wrong: &'static str,
    /// The note of a form that is not readable.
    pub form_unreadable: &'static str,
    /// The note of a decision form that is not readable.
    pub decision_form_unreadable: &'static str,
    /// The note of a discard form that is not readable.
    pub discard_form_unreadable: &'static str,
    /// The note of a checkpoint that is not there.
    pub checkpoint_unknown: &'static str,
    /// The note of a page whose review version is not known.
    pub review_version_unknown: &'static str,
    /// The note of a page that is not there.
    pub page_unknown: &'static str,
    /// The note of a session whose operator is not there.
    pub operator_session_unknown: &'static str,
    /// The note of a range that ended before it started.
    pub range_reversed: &'static str,
    /// The note of a decision without a reading to keep.
    pub keep_missing: &'static str,
    /// The note of a reading to keep that is not there.
    pub keep_unknown: &'static str,
    /// The note of a replacement without a saturation.
    pub saturation_missing: &'static str,
    /// The note of a saturation that is not a number.
    pub saturation_not_a_number: &'static str,
    /// The note of a replacement without a heart rate.
    pub heart_rate_missing: &'static str,
    /// The note of a heart rate that is not a number.
    pub heart_rate_not_a_number: &'static str,
    /// The note of a replacement without a moment.
    pub moment_missing: &'static str,
    /// The note of a moment that is not a date and a time.
    pub moment_not_a_date_time: &'static str,
    /// The note of a replacement without a time zone.
    pub zone_missing: &'static str,
    /// The note of a kept reading.
    pub result_kept: &'static str,
    /// The note of an entered replacement.
    pub result_replaced: &'static str,
    /// The note of a discarded checkpoint.
    pub result_discarded: &'static str,
    /// The note of a checkpoint that changed while the page was open.
    pub stale_feedback: &'static str,
    /// The note of a checkpoint that does not wait any more.
    pub not_in_review: &'static str,
    /// The detail of a decision that kept no readable version.
    pub decision_kept_short: &'static str,
}

impl Text {
    /// The label of the sign-out button.
    pub fn sign_out(&self, operator: &str) -> String {
        match self.language {
            Language::English => format!("Sign out ({operator})"),
            Language::Chinese => format!("退出（{operator}）"),
        }
    }

    /// The caption of the pending list.
    pub fn pending_caption(&self, count: impl Borrow<usize>) -> String {
        let count = *count.borrow();
        match self.language {
            Language::English => match count {
                1 => "1 checkpoint waits for a decision".to_string(),
                _ => format!("{count} checkpoints wait for a decision"),
            },
            Language::Chinese => format!("{count} 个检查点等待决定"),
        }
    }

    /// The note of a pending list without a checkpoint.
    pub fn no_pending(&self, from: &str, through: &str) -> String {
        match self.language {
            Language::English => {
                format!("No checkpoint waits for a decision between {from} and {through}.")
            }
            Language::Chinese => {
                format!("{from} 到 {through} 之间没有等待决定的检查点。")
            }
        }
    }

    /// The heading of the page of a checkpoint.
    pub fn checkpoint_heading(&self, label: &str, date: &str) -> String {
        match self.language {
            Language::English => format!("{label} on {date}"),
            Language::Chinese => format!("{date} 的{label}"),
        }
    }

    /// The sentence of the accepted reading of a checkpoint.
    pub fn accepted_reading(&self, spo2: &str, heart_rate: &str, at: &str) -> String {
        match self.language {
            Language::English => {
                format!("The accepted reading is {spo2} and {heart_rate} at {at}.")
            }
            Language::Chinese => {
                format!("已采纳的读数是 {spo2} 和 {heart_rate}，测量于 {at}。")
            }
        }
    }

    /// The caption of the comparison of the versions.
    pub fn comparison_caption(&self, label: &str, date: &str) -> String {
        match self.language {
            Language::English => format!("The versions of {label} on {date}, side by side"),
            Language::Chinese => format!("{date} 的{label}各版本并列"),
        }
    }

    /// The number of a version.
    pub fn version_number(&self, number: impl Borrow<usize>) -> String {
        let number = *number.borrow();
        match self.language {
            Language::English => format!("Version {number}"),
            Language::Chinese => format!("第 {number} 版"),
        }
    }

    /// The description of the choice of a version.
    pub fn keep_version_of(&self, source: &str) -> String {
        match self.language {
            Language::English => format!("Keep this version of {source}"),
            Language::Chinese => format!("保留来自{source}的这一版"),
        }
    }

    /// The question of the page that confirms a discard.
    pub fn discard_question(&self, count: impl Borrow<usize>, label: &str, date: &str) -> String {
        let count = *count.borrow();
        match self.language {
            Language::English => match count {
                1 => format!("Discard the reading of {label} on {date}?"),
                _ => format!("Discard the {count} readings of {label} on {date}?"),
            },
            Language::Chinese => format!("要丢弃 {date} {label} 的 {count} 条读数吗？"),
        }
    }

    /// The sentence that names the readings of a checkpoint.
    pub fn discard_received(
        &self,
        checkpoint_id: &str,
        date: &str,
        count: impl Borrow<usize>,
    ) -> String {
        let count = *count.borrow();
        match self.language {
            Language::English => match count {
                1 => format!("The checkpoint {checkpoint_id} of {date} received one reading:"),
                _ => format!("The checkpoint {checkpoint_id} of {date} received {count} readings:"),
            },
            Language::Chinese => {
                format!("{date} 的检查点 {checkpoint_id} 收到 {count} 条读数：")
            }
        }
    }

    /// The button that confirms a discard.
    pub fn discard_confirm(&self, count: impl Borrow<usize>) -> String {
        let count = *count.borrow();
        match self.language {
            Language::English => match count {
                1 => "Discard the reading".to_string(),
                _ => format!("Discard the {count} readings"),
            },
            Language::Chinese => format!("丢弃这 {count} 条读数"),
        }
    }

    /// A saturation with its unit.
    pub fn percent(&self, value: impl Display) -> String {
        match self.language {
            Language::English => format!("{value} %"),
            Language::Chinese => format!("{value}%"),
        }
    }

    /// A heart rate with its unit.
    pub fn beats(&self, value: impl Display) -> String {
        match self.language {
            Language::English => format!("{value} bpm"),
            Language::Chinese => format!("{value} 次/分"),
        }
    }

    /// The detail of a decision that kept the reading of a phone.
    pub fn decision_kept(&self, device: &str, spo2: &str, heart_rate: &str, at: &str) -> String {
        match self.language {
            Language::English => {
                format!("Kept the reading of {device} ({spo2} and {heart_rate} at {at}).")
            }
            Language::Chinese => {
                format!("保留了{device}的读数（{spo2}、{heart_rate}，测量于 {at}）。")
            }
        }
    }

    /// The detail of a decision that discarded the readings.
    pub fn decision_discarded(&self, count: usize) -> String {
        match self.language {
            Language::English => match count {
                1 => "Discarded one reading; the checkpoint became a gap.".to_string(),
                _ => format!("Discarded {count} readings; the checkpoint became a gap."),
            },
            Language::Chinese => format!("丢弃了 {count} 条读数；检查点成为空白。"),
        }
    }

    /// The detail of a decision that entered a replacement.
    pub fn decision_entered(&self, spo2: &str, heart_rate: &str, at: &str) -> String {
        match self.language {
            Language::English => {
                format!("Entered {spo2} and {heart_rate} at {at} by hand.")
            }
            Language::Chinese => {
                format!("手动录入了 {spo2}、{heart_rate}，测量于 {at}。")
            }
        }
    }

    /// The note of a start date that is not a date.
    pub fn start_date_not_a_date(&self, value: &str) -> String {
        match self.language {
            Language::English => format!("The start date {value} is not a date."),
            Language::Chinese => format!("开始日期 {value} 不是日期。"),
        }
    }

    /// The note of an end date that is not a date.
    pub fn end_date_not_a_date(&self, value: &str) -> String {
        match self.language {
            Language::English => format!("The end date {value} is not a date."),
            Language::Chinese => format!("结束日期 {value} 不是日期。"),
        }
    }

    /// The note of a checkpoint that the filter does not know.
    pub fn checkpoint_not_known(&self, value: &str) -> String {
        match self.language {
            Language::English => format!("The checkpoint {value} is not known."),
            Language::Chinese => format!("检查点 {value} 不存在。"),
        }
    }

    /// The note of a range that was shortened.
    pub fn range_shortened(&self, days: i64) -> String {
        match self.language {
            Language::English => {
                format!("The range is limited to {days} days, so it was shortened.")
            }
            Language::Chinese => format!("范围最多 {days} 天，因此已缩短。"),
        }
    }

    /// The note of a range that the review refused.
    pub fn range_not_usable(&self, detail: &str) -> String {
        match self.language {
            Language::English => format!("The range is not usable: {detail}"),
            Language::Chinese => format!("范围无法使用：{detail}"),
        }
    }

    /// The position of a page of the values.
    pub fn page_of(&self, page: impl Borrow<usize>, pages: impl Borrow<usize>) -> String {
        let page = *page.borrow();
        let pages = *pages.borrow();
        match self.language {
            Language::English => format!("Page {page} of {pages}"),
            Language::Chinese => format!("第 {page} 页，共 {pages} 页"),
        }
    }

    /// The number of rows the values hold.
    pub fn values_total(&self, rows: impl Borrow<usize>) -> String {
        let rows = *rows.borrow();
        match self.language {
            Language::English => match rows {
                1 => "1 row".to_string(),
                _ => format!("{rows} rows"),
            },
            Language::Chinese => format!("共 {rows} 行"),
        }
    }

    /// The note of an action that the form does not know.
    pub fn action_unknown(&self, action: &str) -> String {
        match self.language {
            Language::English => format!("The action {action} is not known."),
            Language::Chinese => format!("动作 {action} 不存在。"),
        }
    }

    /// The note of a time zone that is not known.
    pub fn zone_not_known(&self, zone: &str) -> String {
        match self.language {
            Language::English => format!("The time zone {zone} is not known."),
            Language::Chinese => format!("时区 {zone} 不存在。"),
        }
    }

    /// The note of a moment that a time zone skips.
    pub fn moment_not_in_zone(&self, local: &str, zone: &str) -> String {
        match self.language {
            Language::English => {
                format!("The moment {local} does not exist in the time zone {zone}.")
            }
            Language::Chinese => {
                format!("在时区 {zone} 中，{local} 这个时刻不存在。")
            }
        }
    }
}

/// The words of the dashboard in English.
pub static ENGLISH: Text = Text {
    language: Language::English,
    app_name: "SpO₂ tracker",
    skip_to_content: "Skip to the main content",
    dashboard_nav: "Dashboard",
    pending_reviews: "Pending reviews",
    trends: "Trends",
    pair_a_phone: "Pair a phone",
    language_nav: "Language",
    language_auto: "Follow the browser",
    language_english: "English",
    language_chinese: "简体中文",
    title_sign_in: "Sign in",
    title_pending: "Pending reviews",
    title_checkpoint: "Review a checkpoint",
    title_discard: "Discard the readings",
    title_pairing: "Pair a phone",
    title_trends: "Trends",
    title_error: "Something went wrong",
    operator_name: "Operator name",
    password: "Password",
    sign_in: "Sign in",
    back_to_reviews: "Back to the pending reviews",
    pending_heading: "The checkpoints that wait",
    from: "From",
    through: "Through",
    show_range: "Show the range",
    tracking_date: "Tracking date",
    checkpoint: "Checkpoint",
    versions_waiting: "The versions that wait",
    review: "Review",
    open_review: "Open the review",
    state: "State",
    review_version: "Review version",
    source: "Source",
    versions_heading: "The versions of this checkpoint",
    versions_note: "Every version of the same piece of data stands side by side: one column per version and one row per field. The fields the versions disagree on are marked, and a version whose value stands out is marked as well.",
    no_reading_arrived: "No reading arrived for this checkpoint.",
    the_field: "The field",
    kept: "kept",
    arrived_later: "arrived after the last decision",
    keep_this_version: "Keep this version",
    versions_disagree: "the versions disagree",
    pick_hint: "Pick the version that is right and keep it. It becomes the reading of the checkpoint, and the other versions stay in the history.",
    keep_chosen: "Keep the chosen version",
    other_decisions: "The other decisions",
    enter_replacement: "Enter a replacement",
    spo2_in_percent: "SpO₂ in percent",
    heart_rate_in_bpm: "Heart rate in beats per minute",
    measured_at_label: "Measured at, in the time zone below",
    zone_of_measurement: "Time zone of the measurement",
    enter_the_replacement: "Enter the replacement",
    discard_readings: "Discard the readings",
    discard_note: "The readings stay visible in the history and the checkpoint becomes a gap.",
    see_discard: "Look at the discard before doing it",
    history: "History",
    no_decision_yet: "No decision was made yet.",
    discarded_readings: "The discarded readings",
    discarded_caption: "The readings that were discarded; they stay visible in the history",
    measured_at: "Measured at",
    heart_rate: "Heart rate",
    bpm_unit: "bpm",
    saturation: "Saturation",
    discard_warning: "The readings stay in the history of the checkpoint. The checkpoint itself becomes a gap and counts as a missing reading.",
    back_without_discarding: "Go back to the review without discarding",
    the_range: "The range",
    every_checkpoint: "Every checkpoint",
    the_graphs: "The graphs",
    graphs_note: "A line breaks at a day without a reading. A mark under a day means a checkpoint of that day waits for a decision. A discarded checkpoint is left out of the graphs.",
    saturation_of_range: "The saturation of every day of the range",
    heart_rate_of_range: "The heart rate of every day of the range",
    chart_fallback: "The exact values are in the table below.",
    the_values: "The values",
    values_caption: "Every checkpoint of the range with its exact values",
    filter_values: "Filter",
    page_previous: "Previous page",
    page_next: "Next page",
    values_pages: "The pages of the values",
    values_empty: "No checkpoint falls in this range.",
    pairing_heading: "Pair a phone",
    pairing_note: "The phone reads this code under \"Pair with the backend\" in its settings. The code holds for five minutes and can be used once, so give a new code when the phone is ready.",
    pairing_noscript: "The QR code needs a script to draw it. The phone can only read a code that is drawn, so open the page in a browser that runs scripts.",
    address_of_backend: "Address of the backend",
    key_fingerprint: "Fingerprint of the key",
    code_expires_at: "The code expires at",
    new_code: "Give me a new code",
    qr_alt: "The pairing code of the backend",
    status_missing: "Missing",
    status_accepted: "Accepted",
    status_needs_review: "Waiting for a decision",
    status_discarded: "Discarded, the checkpoint is a gap",
    source_of_phone: "A reading of a phone",
    source_manual: "Entered by the operator",
    source_phone_short: "A phone",
    checkpoint_morning_quiet: "Morning quiet",
    checkpoint_lunchtime: "Lunchtime",
    checkpoint_movement: "Movement",
    checkpoint_sleep_time: "Sleep time",
    action_kept_one: "Kept one reading",
    action_discarded_all: "Discarded every reading",
    action_replacement: "Entered a replacement",
    outcome_accepted: "Accepted",
    outcome_waiting: "Waiting for a decision",
    outcome_discarded: "Discarded",
    outcome_missing: "No reading",
    field_saturation: "Saturation",
    field_heart_rate: "Heart rate",
    field_measured_at: "Measured at",
    field_received_at: "Received at",
    field_revision: "Revision",
    sign_in_form_unreadable: "The sign-in form is not readable.",
    dashboard_closed: "The dashboard has no operator credential.",
    operator_unknown: "The operator is unknown.",
    password_wrong: "The password is wrong.",
    form_unreadable: "The form is not readable.",
    decision_form_unreadable: "The form of the decision is not readable.",
    discard_form_unreadable: "The form of the discard is not readable.",
    checkpoint_unknown: "The checkpoint is unknown.",
    review_version_unknown: "The review version of the page is not known. Load the page again.",
    page_unknown: "This page of the dashboard is not known.",
    operator_session_unknown: "The operator of the session is unknown.",
    range_reversed: "The range ended before it started, so the last days are shown.",
    keep_missing: "The reading to keep is missing.",
    keep_unknown: "The reading to keep is unknown.",
    saturation_missing: "The saturation is missing.",
    saturation_not_a_number: "The saturation is not a number.",
    heart_rate_missing: "The heart rate is missing.",
    heart_rate_not_a_number: "The heart rate is not a number.",
    moment_missing: "The moment of the measurement is missing.",
    moment_not_a_date_time: "The moment of the measurement is not a date and a time.",
    zone_missing: "The time zone is missing.",
    result_kept: "The reading was kept.",
    result_replaced: "The replacement was entered.",
    result_discarded: "The readings were discarded. They stay visible in the history.",
    stale_feedback: "This checkpoint changed while the page was open. Its readings are shown again below, decide again.",
    not_in_review: "This checkpoint does not wait for a decision any more.",
    decision_kept_short: "Kept one reading.",
};

/// The words of the dashboard in Simplified Chinese.
pub static CHINESE: Text = Text {
    language: Language::Chinese,
    app_name: "SpO₂ tracker",
    skip_to_content: "跳到主要内容",
    dashboard_nav: "仪表板",
    pending_reviews: "待复核",
    trends: "趋势",
    pair_a_phone: "配对手机",
    language_nav: "语言",
    language_auto: "跟随浏览器",
    language_english: "English",
    language_chinese: "简体中文",
    title_sign_in: "登录",
    title_pending: "待复核",
    title_checkpoint: "复核检查点",
    title_discard: "丢弃读数",
    title_pairing: "配对手机",
    title_trends: "趋势",
    title_error: "出错了",
    operator_name: "操作员名称",
    password: "密码",
    sign_in: "登录",
    back_to_reviews: "返回待复核",
    pending_heading: "等待决定的检查点",
    from: "从",
    through: "到",
    show_range: "显示该范围",
    tracking_date: "检查点日期",
    checkpoint: "检查点",
    versions_waiting: "等待的各版本",
    review: "复核",
    open_review: "打开复核",
    state: "状态",
    review_version: "复核版本",
    source: "来源",
    versions_heading: "这个检查点的各版本",
    versions_note: "同一份数据的每个版本并排显示：每列一个版本，每行一个字段。各版本不一致的字段会被标出，取值与众不同的版本也会被标出。",
    no_reading_arrived: "这个检查点还没有收到读数。",
    the_field: "字段",
    kept: "已保留",
    arrived_later: "在上次决定之后到达",
    keep_this_version: "保留这一版",
    versions_disagree: "各版本不一致",
    pick_hint: "选择正确的那一版并保留。它将成为该检查点的读数，其他版本仍留在历史中。",
    keep_chosen: "保留选中的版本",
    other_decisions: "其他决定",
    enter_replacement: "录入替代值",
    spo2_in_percent: "SpO₂（%）",
    heart_rate_in_bpm: "心率（次/分）",
    measured_at_label: "测量时间（时区见下）",
    zone_of_measurement: "测量所用时区",
    enter_the_replacement: "提交替代值",
    discard_readings: "丢弃读数",
    discard_note: "读数仍会留在历史中，检查点则成为空白。",
    see_discard: "先查看丢弃的影响",
    history: "历史",
    no_decision_yet: "还没有做出任何决定。",
    discarded_readings: "已丢弃的读数",
    discarded_caption: "被丢弃的读数；它们仍留在历史中",
    measured_at: "测量时间",
    heart_rate: "心率",
    bpm_unit: "次/分",
    saturation: "血氧饱和度",
    discard_warning: "读数仍留在该检查点的历史中。检查点本身成为空白，并算作一条缺失的读数。",
    back_without_discarding: "返回复核，不作丢弃",
    the_range: "日期范围",
    every_checkpoint: "所有检查点",
    the_graphs: "图表",
    graphs_note: "没有读数的那天，折线断开。某天下方有标记，表示那天的某个检查点还在等待决定。被丢弃的检查点不出现在图表中。",
    saturation_of_range: "该范围内每天的血氧饱和度",
    heart_rate_of_range: "该范围内每天的心率",
    chart_fallback: "精确数值见下表。",
    the_values: "数值",
    values_caption: "该范围内每个检查点的精确数值",
    filter_values: "筛选",
    page_previous: "上一页",
    page_next: "下一页",
    values_pages: "数值的分页",
    values_empty: "这个范围内没有检查点。",
    pairing_heading: "配对手机",
    pairing_note: "手机在设置的“与后端配对”中读取这个二维码。二维码在五分钟内有效，且只能使用一次，所以请在手机准备好时再生成新的二维码。",
    pairing_noscript: "二维码需要脚本才能绘制。手机只能读取已经绘制出来的二维码，因此请在允许运行脚本的浏览器中打开此页面。",
    address_of_backend: "后端地址",
    key_fingerprint: "密钥指纹",
    code_expires_at: "二维码有效期至",
    new_code: "换一个新二维码",
    qr_alt: "后端的配对二维码",
    status_missing: "缺失",
    status_accepted: "已采纳",
    status_needs_review: "等待决定",
    status_discarded: "已丢弃，检查点成为空白",
    source_of_phone: "手机记录的读数",
    source_manual: "操作员手动录入",
    source_phone_short: "手机",
    checkpoint_morning_quiet: "晨间静息",
    checkpoint_lunchtime: "午餐时段",
    checkpoint_movement: "活动时段",
    checkpoint_sleep_time: "睡前",
    action_kept_one: "保留了一条读数",
    action_discarded_all: "丢弃了全部读数",
    action_replacement: "录入了替代值",
    outcome_accepted: "已采纳",
    outcome_waiting: "等待决定",
    outcome_discarded: "已丢弃",
    outcome_missing: "没有读数",
    field_saturation: "血氧饱和度",
    field_heart_rate: "心率",
    field_measured_at: "测量时间",
    field_received_at: "收到时间",
    field_revision: "修订号",
    sign_in_form_unreadable: "登录表单无法读取。",
    dashboard_closed: "仪表板没有配置操作员凭据。",
    operator_unknown: "操作员不存在。",
    password_wrong: "密码不正确。",
    form_unreadable: "表单无法读取。",
    decision_form_unreadable: "决定的表单无法读取。",
    discard_form_unreadable: "丢弃的表单无法读取。",
    checkpoint_unknown: "检查点不存在。",
    review_version_unknown: "页面的复核版本已失效，请重新加载页面。",
    page_unknown: "仪表板没有这个页面。",
    operator_session_unknown: "会话的操作员不存在。",
    range_reversed: "范围的结束早于开始，因此显示最近几天。",
    keep_missing: "没有指定要保留的读数。",
    keep_unknown: "要保留的读数不存在。",
    saturation_missing: "缺少血氧饱和度。",
    saturation_not_a_number: "血氧饱和度不是数字。",
    heart_rate_missing: "缺少心率。",
    heart_rate_not_a_number: "心率不是数字。",
    moment_missing: "缺少测量时间。",
    moment_not_a_date_time: "测量时间不是日期和时间。",
    zone_missing: "缺少时区。",
    result_kept: "已保留该读数。",
    result_replaced: "已录入替代值。",
    result_discarded: "已丢弃这些读数，它们仍留在历史中。",
    stale_feedback: "页面打开期间这个检查点发生了变化。下方重新显示了它的读数，请再次决定。",
    not_in_review: "这个检查点不再等待决定。",
    decision_kept_short: "保留了一条读数。",
};

/// Reads one cookie of a request.
fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .find_map(|pair| {
            let (key, value) = pair.split_once('=')?;
            (key.trim() == name).then(|| value.trim().to_string())
        })
}

/// Reads the first value of a header.
fn header_value(headers: &HeaderMap, name: header::HeaderName) -> Option<String> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_names_a_language() {
        assert_eq!(Language::from_code("en"), Some(Language::English));
        assert_eq!(Language::from_code("ZH"), Some(Language::Chinese));
        assert_eq!(Language::from_code("de"), None);
        assert_eq!(Language::from_code(""), None);
    }

    #[test]
    fn the_browser_language_wins_by_its_weight() {
        assert_eq!(
            Language::from_accept_language("en-US,en;q=0.9,zh-CN;q=0.8"),
            Some(Language::English)
        );
        assert_eq!(
            Language::from_accept_language("en-US;q=0.3,zh-CN;q=0.9"),
            Some(Language::Chinese)
        );
        assert_eq!(Language::from_accept_language("de-DE,fr;q=0.8"), None);
        assert_eq!(
            Language::from_accept_language("zh-CN;q=0, en;q=0.1"),
            Some(Language::English)
        );
    }

    #[test]
    fn the_choice_of_the_operator_beats_the_browser() {
        let mut headers = HeaderMap::new();
        headers.insert(header::ACCEPT_LANGUAGE, "zh-CN".parse().unwrap());
        assert_eq!(of(&headers).language, Language::Chinese);

        headers.insert(
            header::COOKIE,
            format!("{LANGUAGE_COOKIE}=en").parse().unwrap(),
        );
        let words = of(&headers);
        assert_eq!(words.language, Language::English);
        assert_eq!(words.choice, "en");
    }

    #[test]
    fn a_request_without_a_language_is_english() {
        let words = of(&HeaderMap::new());
        assert_eq!(words.language, Language::English);
        assert_eq!(words.choice, "auto");
        assert_eq!(words.html_lang, "en");
    }

    #[test]
    fn the_cookie_of_a_choice_holds_it_and_the_cookie_of_the_browser_clears_it() {
        assert!(language_cookie("zh").starts_with("tracker_language=zh;"));
        assert!(language_cookie("zh").contains("Max-Age=31536000"));
        assert!(language_cookie("auto").contains("Max-Age=0"));
    }
}

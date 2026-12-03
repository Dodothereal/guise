//! Country, language and time zone tables used to make a profile match its proxy's location.

/// Primary language tag for a country (ISO 3166-1 alpha-2), the way most people there set it.
pub fn primary_language(country: &str) -> Option<&'static str> {
    let cc = country.to_ascii_uppercase();
    let tag = match cc.as_str() {
        "US" => "en-US",
        "GB" | "UK" => "en-GB",
        "CA" => "en-CA",
        "AU" => "en-AU",
        "NZ" => "en-NZ",
        "IE" => "en-IE",
        "ZA" => "en-ZA",
        "IN" => "en-IN",
        "SG" => "en-SG",
        "PH" => "en-PH",
        "NG" => "en-NG",
        "KE" => "en-KE",
        "DE" => "de-DE",
        "AT" => "de-AT",
        "CH" => "de-CH",
        "LI" => "de-LI",
        "LU" => "fr-LU",
        "FR" => "fr-FR",
        "BE" => "fr-BE",
        "MC" => "fr-MC",
        "SN" => "fr-SN",
        "CI" => "fr-CI",
        "MA" => "fr-MA",
        "ES" => "es-ES",
        "MX" => "es-MX",
        "AR" => "es-AR",
        "CO" => "es-CO",
        "CL" => "es-CL",
        "PE" => "es-PE",
        "VE" => "es-VE",
        "EC" => "es-EC",
        "UY" => "es-UY",
        "PY" => "es-PY",
        "BO" => "es-BO",
        "CR" => "es-CR",
        "PA" => "es-PA",
        "DO" => "es-DO",
        "GT" => "es-GT",
        "HN" => "es-HN",
        "SV" => "es-SV",
        "NI" => "es-NI",
        "PR" => "es-PR",
        "CU" => "es-CU",
        "PT" => "pt-PT",
        "BR" => "pt-BR",
        "AO" => "pt-AO",
        "MZ" => "pt-MZ",
        "IT" => "it-IT",
        "SM" => "it-SM",
        "NL" => "nl-NL",
        "PL" => "pl-PL",
        "CZ" => "cs-CZ",
        "SK" => "sk-SK",
        "HU" => "hu-HU",
        "RO" => "ro-RO",
        "MD" => "ro-MD",
        "BG" => "bg-BG",
        "GR" => "el-GR",
        "CY" => "el-CY",
        "SE" => "sv-SE",
        "NO" => "nb-NO",
        "DK" => "da-DK",
        "FI" => "fi-FI",
        "IS" => "is-IS",
        "EE" => "et-EE",
        "LV" => "lv-LV",
        "LT" => "lt-LT",
        "SI" => "sl-SI",
        "HR" => "hr-HR",
        "RS" => "sr-RS",
        "BA" => "bs-BA",
        "ME" => "sr-ME",
        "MK" => "mk-MK",
        "AL" => "sq-AL",
        "MT" => "mt-MT",
        "RU" => "ru-RU",
        "BY" => "be-BY",
        "UA" => "uk-UA",
        "KZ" => "ru-KZ",
        "UZ" => "uz-UZ",
        "GE" => "ka-GE",
        "AM" => "hy-AM",
        "AZ" => "az-AZ",
        "TR" => "tr-TR",
        "IL" => "he-IL",
        "SA" => "ar-SA",
        "AE" => "ar-AE",
        "EG" => "ar-EG",
        "QA" => "ar-QA",
        "KW" => "ar-KW",
        "BH" => "ar-BH",
        "OM" => "ar-OM",
        "JO" => "ar-JO",
        "LB" => "ar-LB",
        "IQ" => "ar-IQ",
        "DZ" => "ar-DZ",
        "TN" => "ar-TN",
        "IR" => "fa-IR",
        "PK" => "ur-PK",
        "BD" => "bn-BD",
        "LK" => "si-LK",
        "NP" => "ne-NP",
        "CN" => "zh-CN",
        "TW" => "zh-TW",
        "HK" => "zh-HK",
        "MO" => "zh-MO",
        "JP" => "ja-JP",
        "KR" => "ko-KR",
        "TH" => "th-TH",
        "VN" => "vi-VN",
        "ID" => "id-ID",
        "MY" => "ms-MY",
        "KH" => "km-KH",
        "MM" => "my-MM",
        "LA" => "lo-LA",
        "MN" => "mn-MN",
        _ => return None,
    };
    Some(tag)
}

/// `navigator.languages` for a country: its language first, English after, as real users do.
pub fn languages_for_country(country: &str) -> Vec<String> {
    match primary_language(country) {
        Some(tag) => expand_languages(&[tag.to_string()]),
        None => vec!["en-US".into(), "en".into()],
    }
}

/// `["de-DE"]` -> `["de-DE", "de", "en-US", "en"]`: add base languages and an English fallback.
pub fn expand_languages(tags: &[String]) -> Vec<String> {
    fn add(out: &mut Vec<String>, t: &str) {
        let t = t.trim();
        if !t.is_empty() && !out.iter().any(|o| o.eq_ignore_ascii_case(t)) {
            out.push(t.to_string());
        }
    }
    let mut out: Vec<String> = Vec::new();
    for t in tags {
        add(&mut out, t);
        if let Some((base, _)) = t.split_once('-') {
            add(&mut out, base);
        }
    }
    if !out.iter().any(|t| t.starts_with("en")) {
        add(&mut out, "en-US");
        add(&mut out, "en");
    }
    out
}

/// The `Accept-Language` header value Chromium sends for a language list.
pub fn accept_language_header(langs: &[String]) -> String {
    let mut parts = Vec::new();
    for (i, l) in langs.iter().enumerate() {
        if i == 0 {
            parts.push(l.clone());
        } else {
            let q = (10 - i as i32).max(1) as f32 / 10.0;
            parts.push(format!("{l};q={q:.1}"));
        }
    }
    parts.join(",")
}

/// Language tags offered in the language picker.
pub const LANGUAGES: &[(&str, &str)] = &[
    ("en-US", "English (United States)"),
    ("en-GB", "English (United Kingdom)"),
    ("en-CA", "English (Canada)"),
    ("en-AU", "English (Australia)"),
    ("en-IN", "English (India)"),
    ("de-DE", "German (Germany)"),
    ("de-AT", "German (Austria)"),
    ("de-CH", "German (Switzerland)"),
    ("fr-FR", "French (France)"),
    ("fr-CA", "French (Canada)"),
    ("fr-BE", "French (Belgium)"),
    ("es-ES", "Spanish (Spain)"),
    ("es-MX", "Spanish (Mexico)"),
    ("es-AR", "Spanish (Argentina)"),
    ("es-US", "Spanish (United States)"),
    ("pt-BR", "Portuguese (Brazil)"),
    ("pt-PT", "Portuguese (Portugal)"),
    ("it-IT", "Italian"),
    ("nl-NL", "Dutch"),
    ("pl-PL", "Polish"),
    ("cs-CZ", "Czech"),
    ("sk-SK", "Slovak"),
    ("hu-HU", "Hungarian"),
    ("ro-RO", "Romanian"),
    ("bg-BG", "Bulgarian"),
    ("el-GR", "Greek"),
    ("sv-SE", "Swedish"),
    ("nb-NO", "Norwegian"),
    ("da-DK", "Danish"),
    ("fi-FI", "Finnish"),
    ("et-EE", "Estonian"),
    ("lv-LV", "Latvian"),
    ("lt-LT", "Lithuanian"),
    ("sl-SI", "Slovenian"),
    ("hr-HR", "Croatian"),
    ("sr-RS", "Serbian"),
    ("uk-UA", "Ukrainian"),
    ("ru-RU", "Russian"),
    ("tr-TR", "Turkish"),
    ("he-IL", "Hebrew"),
    ("ar-SA", "Arabic (Saudi Arabia)"),
    ("ar-AE", "Arabic (UAE)"),
    ("ar-EG", "Arabic (Egypt)"),
    ("fa-IR", "Persian"),
    ("hi-IN", "Hindi"),
    ("bn-BD", "Bengali"),
    ("ur-PK", "Urdu"),
    ("zh-CN", "Chinese (Simplified)"),
    ("zh-TW", "Chinese (Traditional)"),
    ("zh-HK", "Chinese (Hong Kong)"),
    ("ja-JP", "Japanese"),
    ("ko-KR", "Korean"),
    ("th-TH", "Thai"),
    ("vi-VN", "Vietnamese"),
    ("id-ID", "Indonesian"),
    ("ms-MY", "Malay"),
    ("fil-PH", "Filipino"),
];

/// IANA time zones offered in the time zone picker.
pub const TIMEZONES: &[&str] = &[
    "Pacific/Honolulu",
    "America/Anchorage",
    "America/Los_Angeles",
    "America/Vancouver",
    "America/Tijuana",
    "America/Phoenix",
    "America/Denver",
    "America/Edmonton",
    "America/Chicago",
    "America/Mexico_City",
    "America/Winnipeg",
    "America/Guatemala",
    "America/Costa_Rica",
    "America/New_York",
    "America/Toronto",
    "America/Detroit",
    "America/Havana",
    "America/Bogota",
    "America/Lima",
    "America/Panama",
    "America/Caracas",
    "America/Halifax",
    "America/Puerto_Rico",
    "America/Santo_Domingo",
    "America/La_Paz",
    "America/Santiago",
    "America/Asuncion",
    "America/St_Johns",
    "America/Sao_Paulo",
    "America/Argentina/Buenos_Aires",
    "America/Montevideo",
    "Atlantic/Azores",
    "Atlantic/Reykjavik",
    "Europe/London",
    "Europe/Dublin",
    "Europe/Lisbon",
    "Africa/Casablanca",
    "Africa/Lagos",
    "Europe/Paris",
    "Europe/Berlin",
    "Europe/Amsterdam",
    "Europe/Brussels",
    "Europe/Madrid",
    "Europe/Rome",
    "Europe/Vienna",
    "Europe/Zurich",
    "Europe/Stockholm",
    "Europe/Oslo",
    "Europe/Copenhagen",
    "Europe/Warsaw",
    "Europe/Prague",
    "Europe/Budapest",
    "Europe/Belgrade",
    "Europe/Zagreb",
    "Africa/Cairo",
    "Africa/Johannesburg",
    "Europe/Athens",
    "Europe/Bucharest",
    "Europe/Sofia",
    "Europe/Helsinki",
    "Europe/Kyiv",
    "Europe/Riga",
    "Europe/Vilnius",
    "Europe/Tallinn",
    "Asia/Jerusalem",
    "Asia/Beirut",
    "Europe/Istanbul",
    "Europe/Minsk",
    "Europe/Moscow",
    "Asia/Riyadh",
    "Asia/Baghdad",
    "Asia/Qatar",
    "Africa/Nairobi",
    "Asia/Tehran",
    "Asia/Dubai",
    "Asia/Baku",
    "Asia/Tbilisi",
    "Asia/Yerevan",
    "Asia/Kabul",
    "Asia/Karachi",
    "Asia/Tashkent",
    "Asia/Yekaterinburg",
    "Asia/Kolkata",
    "Asia/Colombo",
    "Asia/Kathmandu",
    "Asia/Dhaka",
    "Asia/Almaty",
    "Asia/Yangon",
    "Asia/Bangkok",
    "Asia/Ho_Chi_Minh",
    "Asia/Jakarta",
    "Asia/Novosibirsk",
    "Asia/Shanghai",
    "Asia/Hong_Kong",
    "Asia/Taipei",
    "Asia/Singapore",
    "Asia/Kuala_Lumpur",
    "Asia/Manila",
    "Australia/Perth",
    "Asia/Seoul",
    "Asia/Tokyo",
    "Australia/Darwin",
    "Australia/Adelaide",
    "Australia/Brisbane",
    "Australia/Sydney",
    "Australia/Melbourne",
    "Pacific/Guam",
    "Asia/Vladivostok",
    "Pacific/Noumea",
    "Pacific/Auckland",
    "Pacific/Fiji",
    "UTC",
];

/// Display name for a language tag, falling back to the tag.
pub fn language_name(tag: &str) -> &str {
    LANGUAGES.iter().find(|(t, _)| t.eq_ignore_ascii_case(tag)).map(|(_, n)| *n).unwrap_or(tag)
}

/// Unicode regional-indicator flag for a country code ("DE" -> 🇩🇪). Falls back to the code.
pub fn flag(country: &str) -> String {
    let cc = country.to_ascii_uppercase();
    if cc.len() != 2 || !cc.bytes().all(|b| b.is_ascii_uppercase()) {
        return cc;
    }
    cc.chars().map(|c| char::from_u32(0x1F1E6 + (c as u32 - 'A' as u32)).unwrap_or(c)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn languages() {
        assert_eq!(languages_for_country("de"), ["de-DE", "de", "en-US", "en"]);
        assert_eq!(languages_for_country("US"), ["en-US", "en"]);
        assert_eq!(languages_for_country("ZZ"), ["en-US", "en"]);
        assert_eq!(expand_languages(&["en-GB".into(), "fr-FR".into()]), ["en-GB", "en", "fr-FR", "fr"]);
        assert_eq!(accept_language_header(&["de-DE".into(), "de".into(), "en".into()]), "de-DE,de;q=0.9,en;q=0.8");
        assert!(TIMEZONES.contains(&"Europe/Berlin"));
        assert_eq!(language_name("de-DE"), "German (Germany)");
    }
}

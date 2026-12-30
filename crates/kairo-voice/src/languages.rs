//! TinyASR's language packs (Telegram, Apache 2.0 licence), at one exact revision.
//! Made from the list at https://huggingface.co/TelegramMessenger/TinyASR; the
//! same file is in Nekoma and Kairo.

pub const FROM: &str = "https://huggingface.co/TelegramMessenger/TinyASR/resolve/0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239/models/";

/// A file: its name (there with `.gz`), and its download's size and SHA-256.
pub type File = (&'static str, u64, &'static str);

/// Tells speech from silence; every language needs it.
pub const VAD: File = ("silero_vad.onnx", 1_936_861, "4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13");

pub const PACKS: [File; 37] = [
    ("am.tzf", 36_730_123, "51a75b6df8bdc1b1d220015c5a9849499dfe63b8e1c59b7e9d4fa5777f6bb827"),
    ("ar.tzf", 31_288_180, "ab77dcb6a17fd2b4b0d0ecf1534f6b1147ab28dbabcd6e5a4c4340bdd5eeb4e3"),
    ("be.tzf", 36_771_925, "550c75a2e67f7d9a8f9a294a30d174ea3d4e6823035ce7905581f034c406f744"),
    ("bg-sr-hr-bs-sl-mk.tzf", 36_792_910, "5a0818f88129b4ca15a6e5684901329a056661d9b8b8025d69ac8bb242d9d189"),
    ("bn.tzf", 35_834_382, "acf676cdf33b97072f83224a5af7af105f1a4d86d7e448b6a4afc5d387cba791"),
    ("el.tzf", 35_845_004, "d3f8672c1908d2bcc34c92ee33b32ea89deea0c0e94559b923d5b4a7f3cc2361"),
    ("en-es-it-pt.tzf", 32_201_841, "7f2dcfcf16abd076769291aff538afa48ae08697c1ec69b90c7b9896f28b2e20"),
    ("en-km.tzf", 30_127_841, "3c967ecf85208ef859f8610084df306b844f01a82f072aeda1413f960774d590"),
    ("en-ru-uk.tzf", 33_400_935, "5215d4e6c90b9c119f1267862d83833ba5b6ea9c28c5df4ebefe4265e26f2f53"),
    ("fa.tzf", 35_815_690, "88dce8f9af55e337f325834222808017fe5764a35e5a8ac52375b4779808e71f"),
    ("fr-de.tzf", 32_274_593, "bad824503ae2250abab9004e36e863746e540209e01200a2294314e185a6b226"),
    ("gu-bn-pa-si-or-as.tzf", 38_290_793, "5199fb8981ed019731d7baa1b078043607814b9c10ee76f0ef741a4583d9c83d"),
    ("he.tzf", 37_799_563, "dcda824d137c690816796803af6dfccaab82beb3a1d9387e446803b12aa2d365"),
    ("hi-mr-ur.tzf", 31_845_582, "e3e961db0dfb0fc7508b70015280a1e7aae97d5a458840ca08b7d475e59a94ed"),
    ("hu-fi-et.tzf", 37_774_766, "1a9748a89206e1dd0d34111d36e9c26e6ce81118da9258287601adcaaebca353"),
    ("id-ms.tzf", 31_307_736, "5f4dc3a9a59b4ffbac3dfcef3cbd487c1859cb3967f38c1400e7a85230ae7eac"),
    ("ja.tzf", 38_764_152, "a45ae9ceefd835f445129186d305162ee40a2c7603b2c8bd762e4a51cbb303d7"),
    ("ka-hy.tzf", 36_813_389, "28977ea8f4dae34968e1bc8f717dc8c34773fdbad97e5991c4fa369e22e5d73b"),
    ("kk-ky.tzf", 37_766_858, "9af0bc3bb49824d7c5e02a9f81118b19d5d8984af75479a8ab18e8e0ccc7bd12"),
    ("ko.tzf", 37_771_646, "90628502ceb88b0d06f7d47a0d01f2a2c5be7ff5df940050c8a58837396a24f0"),
    ("ku.tzf", 36_787_158, "142e1985f19571e75761fecd7d40d27d67f6c21090e4245cdebbb28205b08ae8"),
    ("lt-lv.tzf", 36_807_639, "908d833e27a77289c20ff114b9567e45836d33eb7b79af037df649906b7d6991"),
    ("mn.tzf", 36_715_471, "4ad0c074a4996f2e7de27a96504b5967fb53dc218b1c701c7c7b34d87f50f295"),
    ("my.tzf", 35_838_550, "d0deec7b8c745e5f66424c3b98e745d300b0c5f881372a040216dfcbdffda7ce"),
    ("nl-sv-no-da-is-af.tzf", 38_278_216, "f3953e13b986071c11fc333ae6d9ca973fc0a67e9364fb5203e4ac7082e8d234"),
    ("pl-cs-sk.tzf", 31_813_763, "66ecf9a7b787e9dc77e8b1eb56357e38f309101ea8c531825b34961f8da891fd"),
    ("ro-sq.tzf", 36_809_390, "3ded1e7a2330cf38ebabbf1521d90f91ab6f3c32fbf01be009910fc190546d91"),
    ("ta-te-kn-ml.tzf", 38_749_394, "650a602c38c3472f0edc7aed79419fa059dc1b8887dc2e49e2333503add04853"),
    ("tg.tzf", 36_742_394, "362f72d70df36b7c7dfeb78b440165d2c3035468dcb39eed0997aa371ebe2f69"),
    ("th-lo.tzf", 36_804_870, "0293cfe94a3a344c308365e348570427d6436f7bcc737da961d69eedc4c2b7d8"),
    ("tk.tzf", 36_778_359, "17c8a03f92f6a80f3d20536fea81b685b8fe801f7b2226c767cf0f27fb27c967"),
    ("tr-az.tzf", 31_313_496, "8c24de3262e4615cb0734a32be7ebf9e48eaddf60d9a9bfd4f95d16bb0691a78"),
    ("tt-ba.tzf", 37_754_681, "3417ec872ce7cd9fff0935534a01d788d05b66d5c3e1b6c84f2b46d020442052"),
    ("uz.tzf", 34_192_838, "28593eb4d94907077162a508c3953913e25ee1ae7e1c49888812e86e4a955546"),
    ("vi.tzf", 36_794_068, "57435cb0ccc03aabd571b15fe550dcb5474f7abc75d4e7f541aaa7d5cf6d25fe"),
    ("yue.tzf", 39_728_127, "8e7cce5aed5c546930259bb7f0eb5073b72194c2a403775b5b30e00c32fec29e"),
    ("zh.tzf", 37_248_428, "533cd1ccf30fc6f4e0308dfa81f80f0323bacc51a927c1850a24e7a8e176bb59"),
];

/// A language: its name, its code in the pack, and the pack.
pub const LANGUAGES: [(&str, &str, &str); 78] = [
    ("Afrikaans", "af", "nl-sv-no-da-is-af.tzf"),
    ("Albanian", "sq", "ro-sq.tzf"),
    ("Amharic", "am", "am.tzf"),
    ("Arabic", "ar", "ar.tzf"),
    ("Armenian", "hy", "ka-hy.tzf"),
    ("Assamese", "as", "gu-bn-pa-si-or-as.tzf"),
    ("Azerbaijani", "az", "tr-az.tzf"),
    ("Bashkir", "ba", "tt-ba.tzf"),
    ("Belarusian", "be", "be.tzf"),
    ("Bengali", "bn", "bn.tzf"),
    ("Bosnian", "bs", "bg-sr-hr-bs-sl-mk.tzf"),
    ("Bulgarian", "bg", "bg-sr-hr-bs-sl-mk.tzf"),
    ("Burmese", "my", "my.tzf"),
    ("Cantonese", "yue", "yue.tzf"),
    ("Chinese (Simplified)", "zh-Hans", "zh.tzf"),
    ("Chinese (Traditional)", "zh-Hant", "zh.tzf"),
    ("Croatian", "hr", "bg-sr-hr-bs-sl-mk.tzf"),
    ("Czech", "cs", "pl-cs-sk.tzf"),
    ("Danish", "da", "nl-sv-no-da-is-af.tzf"),
    ("Dutch", "nl", "nl-sv-no-da-is-af.tzf"),
    ("English", "en", "en-ru-uk.tzf"),
    ("Estonian", "et", "hu-fi-et.tzf"),
    ("Finnish", "fi", "hu-fi-et.tzf"),
    ("French", "fr", "fr-de.tzf"),
    ("Georgian", "ka", "ka-hy.tzf"),
    ("German", "de", "fr-de.tzf"),
    ("Greek", "el", "el.tzf"),
    ("Gujarati", "gu", "gu-bn-pa-si-or-as.tzf"),
    ("Hebrew", "he", "he.tzf"),
    ("Hindi", "hi", "hi-mr-ur.tzf"),
    ("Hungarian", "hu", "hu-fi-et.tzf"),
    ("Icelandic", "is", "nl-sv-no-da-is-af.tzf"),
    ("Indonesian", "id", "id-ms.tzf"),
    ("Italian", "it", "en-es-it-pt.tzf"),
    ("Japanese", "ja", "ja.tzf"),
    ("Kannada", "kn", "ta-te-kn-ml.tzf"),
    ("Kazakh", "kk", "kk-ky.tzf"),
    ("Khmer", "km", "en-km.tzf"),
    ("Korean", "ko", "ko.tzf"),
    ("Kurdish (Kurmanji)", "ku-Kurmanji", "ku.tzf"),
    ("Kurdish (Sorani)", "ku-Sorani", "ku.tzf"),
    ("Kyrgyz", "ky", "kk-ky.tzf"),
    ("Lao", "lo", "th-lo.tzf"),
    ("Latvian", "lv", "lt-lv.tzf"),
    ("Lithuanian", "lt", "lt-lv.tzf"),
    ("Macedonian", "mk", "bg-sr-hr-bs-sl-mk.tzf"),
    ("Malay", "ms", "id-ms.tzf"),
    ("Malayalam", "ml", "ta-te-kn-ml.tzf"),
    ("Marathi", "mr", "hi-mr-ur.tzf"),
    ("Mongolian", "mn", "mn.tzf"),
    ("Norwegian (Bokmål)", "no-Bokmål", "nl-sv-no-da-is-af.tzf"),
    ("Norwegian (Nynorsk)", "no-Nynorsk", "nl-sv-no-da-is-af.tzf"),
    ("Odia", "or", "gu-bn-pa-si-or-as.tzf"),
    ("Persian", "fa", "fa.tzf"),
    ("Polish", "pl", "pl-cs-sk.tzf"),
    ("Portuguese", "pt", "en-es-it-pt.tzf"),
    ("Punjabi", "pa", "gu-bn-pa-si-or-as.tzf"),
    ("Romanian", "ro", "ro-sq.tzf"),
    ("Russian", "ru", "en-ru-uk.tzf"),
    ("Serbian (Cyrillic)", "sr", "bg-sr-hr-bs-sl-mk.tzf"),
    ("Serbian (Latin)", "sr_latn", "bg-sr-hr-bs-sl-mk.tzf"),
    ("Sinhala", "si", "gu-bn-pa-si-or-as.tzf"),
    ("Slovak", "sk", "pl-cs-sk.tzf"),
    ("Slovenian", "sl", "bg-sr-hr-bs-sl-mk.tzf"),
    ("Spanish", "es", "en-es-it-pt.tzf"),
    ("Swedish", "sv", "nl-sv-no-da-is-af.tzf"),
    ("Tajik", "tg", "tg.tzf"),
    ("Tamil", "ta", "ta-te-kn-ml.tzf"),
    ("Tatar", "tt", "tt-ba.tzf"),
    ("Telugu", "te", "ta-te-kn-ml.tzf"),
    ("Thai", "th", "th-lo.tzf"),
    ("Turkish", "tr", "tr-az.tzf"),
    ("Turkmen", "tk", "tk.tzf"),
    ("Ukrainian", "uk", "en-ru-uk.tzf"),
    ("Urdu", "ur", "hi-mr-ur.tzf"),
    ("Uzbek (Cyrillic)", "uz-Cyrl", "uz.tzf"),
    ("Uzbek (Latin)", "uz-Latn", "uz.tzf"),
    ("Vietnamese", "vi", "vi.tzf"),
];

/// The language `code`, or English; and its pack.
pub fn language(code: &str) -> (&'static str, &'static str, File) {
    let find = |code| LANGUAGES.iter().find(|l| l.1 == code);
    let (name, code, pack) = find(code).or(find("en")).expect("English is there");
    (name, code, *PACKS.iter().find(|p| p.0 == *pack).expect("every language has a pack"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_has_its_pack() {
        for (name, code, pack) in LANGUAGES {
            let found = language(code);
            assert_eq!((found.0, found.1, found.2.0), (name, code, pack));
            assert!(found.2.1 > 20_000_000 && found.2.2.len() == 64);
        }
        assert_eq!(language("nonsense").0, "English");
        assert!(PACKS.iter().all(|p| LANGUAGES.iter().any(|l| l.2 == p.0)), "a pack nobody needs");
    }
}

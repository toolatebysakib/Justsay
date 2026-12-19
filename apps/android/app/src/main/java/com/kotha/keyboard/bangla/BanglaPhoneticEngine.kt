package com.kotha.keyboard.bangla

data class PhoneticSuggestions(
    val primary: String,
    val candidates: List<String>
)

/**
 * Pure Kotlin Avro/Phonetic Bangla transliterator.
 *
 * Converts Roman phonetic input (e.g. `ami`, `bangla`, `kotha`, `prothom`, `kShoma`, `kkhoma`,
 * `bangladesh`) into standard Unicode Bengali with automatic vowel signs (`কার`), conjuncts (`যুক্তাক্ষর`),
 * `y`/`r`/`w`-phalas, reph, Bengali numerals (`০-৯`), and dari (`..` / context `.` -> `।`).
 */
object BanglaPhoneticEngine {

    private val COMMON_WORD_OVERRIDES = mapOf(
        "bhalobashi" to "ভালোবাসি",
        "bhalobasi" to "ভালোবাসি",
        "valobashi" to "ভালোবাসি",
        "valobasi" to "ভালোবাসি",
        "bhalobasha" to "ভালোবাসা",
        "valobasha" to "ভালোবাসা",
        "bhalo" to "ভালো",
        "valo" to "ভালো",
        "byasto" to "ব্যস্ত",
        "dhonnobad" to "ধন্যবাদ",
        "dhonnyobad" to "ধন্যবাদ",
        "sorkar" to "সরকার",
        "shorkar" to "সরকার",
        "bangali" to "বাঙালি",
        "oboshsho" to "অবশ্য",
        "oboshshoi" to "অবশ্যই",
        "sotti" to "সত্যি",
        "shotti" to "সত্যি",
        "shomoy" to "সময়",
        "somoy" to "সময়",
        "bhai" to "ভাই",
        "bhay" to "ভাই",
        "bhabna" to "ভাবনা",
        "kothay" to "কোথায়",
        "kemon" to "কেমন",
        "ekhon" to "এখন",
        "tumi" to "তুমি",
        "amader" to "আমাদের",
        "tomader" to "তোমাদের",
        "apni" to "আপনি",
        "apnar" to "আপনার",
        "desh" to "দেশ"
    )

    private val EMAIL_OR_URL_REGEX = Regex(
        "^(https?://|www\\.|[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\\.[A-Za-z]{2,}).*$",
        RegexOption.IGNORE_CASE
    )

    fun shouldBypassTransliteration(token: String): Boolean {
        val t = token.trim()
        if (t.isEmpty()) return false
        return EMAIL_OR_URL_REGEX.matches(t)
    }

    fun transliterate(token: String): PhoneticSuggestions {
        if (token.isEmpty()) {
            return PhoneticSuggestions("", emptyList())
        }
        if (shouldBypassTransliteration(token)) {
            return PhoneticSuggestions(token, listOf(token))
        }

        val ruleOutput = transliterateRules(token)
        val lower = token.lowercase()
        val override = COMMON_WORD_OVERRIDES[lower]

        val candidates = LinkedHashSet<String>()
        if (override != null) {
            candidates.add(override)
        }
        if (ruleOutput.isNotEmpty()) {
            candidates.add(ruleOutput)
        }

        // Context dari option when user types single '.' at the end of a Bangla word
        if (token.endsWith(".") && !token.endsWith("..") && token.length > 1 && ruleOutput.endsWith(".")) {
            candidates.add(ruleOutput.dropLast(1) + "।")
        }

        // Alternative consonant/conjunct interpretation for ambiguous tokens
        if (token.contains("gg") && ruleOutput.contains("জ্ঞ")) {
            candidates.add(ruleOutput.replace("জ্ঞ", "গ্গ"))
        }
        if (token.contains("o", ignoreCase = false) && token.length >= 3) {
            // Also offer 'ো' variant only when explicit common pattern not already covered
            if (lower == "kotha" && !candidates.contains("কোথা")) {
                candidates.add("কোথা")
            }
        }

        candidates.add(token)

        val candidateList = candidates.filter { it.isNotEmpty() }
        val primary = candidateList.firstOrNull() ?: token
        return PhoneticSuggestions(primary = primary, candidates = candidateList)
    }

    fun transliterateWord(token: String): PhoneticSuggestions = transliterate(token)

    /**
     * Transliterates whitespace-delimited words in a full sentence/phrase cleanly.
     */
    fun transliterateText(text: String): String {
        if (text.isEmpty()) return ""
        val sb = StringBuilder(text.length)
        val token = StringBuilder()
        for (ch in text) {
            if (ch.isWhitespace()) {
                if (token.isNotEmpty()) {
                    sb.append(transliterate(token.toString()).primary)
                    token.clear()
                }
                sb.append(ch)
            } else {
                token.append(ch)
            }
        }
        if (token.isNotEmpty()) {
            sb.append(transliterate(token.toString()).primary)
        }
        return sb.toString()
    }

    /**
     * Pure deterministic Avro Phonetic rule engine.
     */
    fun transliterateRules(input: String): String {
        val out = StringBuilder(input.length * 2)
        var i = 0
        var canTakeKar = false
        var canFormConjunct = false

        fun appendConsonant(bengali: String) {
            if (canFormConjunct) {
                out.append('\u09CD')
            }
            out.append(bengali)
            canTakeKar = true
            canFormConjunct = true
        }

        fun appendNonConjunctConsonant(bengali: String) {
            out.append(bengali)
            canTakeKar = true
            canFormConjunct = false
        }

        fun appendVowel(independent: String, kar: String) {
            if (canTakeKar) {
                out.append(kar)
            } else {
                out.append(independent)
            }
            canTakeKar = false
            canFormConjunct = false
        }

        fun appendModifier(mark: String) {
            out.append(mark)
            canTakeKar = false
            canFormConjunct = false
        }

        fun startsWith(token: String): Boolean =
            input.regionMatches(i, token, 0, token.length, ignoreCase = false)

        fun isVowelStartChar(ch: Char): Boolean =
            ch == 'a' || ch == 'A' || ch == 'e' || ch == 'E' || ch == 'i' || ch == 'I' ||
                ch == 'o' || ch == 'O' || ch == 'u' || ch == 'U'

        while (i < input.length) {
            // 4-char sequences
            when {
                startsWith("ShTh") -> {
                    appendConsonant("ষ্ঠ"); i += 4; continue
                }
                startsWith("shch") -> {
                    appendConsonant("শ্চ"); i += 4; continue
                }
            }

            // 3-char sequences
            when {
                startsWith("rri") -> {
                    appendVowel("ঋ", "ৃ"); i += 3; continue
                }
                startsWith("kSh") || startsWith("KSh") -> {
                    appendConsonant("ক্ষ"); i += 3; continue
                }
                startsWith("kkh") || startsWith("Kkh") -> {
                    appendConsonant("ক্ষ"); i += 3; continue
                }
                startsWith("ngg") -> {
                    appendConsonant("ঙ্গ"); i += 3; continue
                }
                startsWith("ngk") -> {
                    appendConsonant("ঙ্ক"); i += 3; continue
                }
                startsWith("jNG") || startsWith("JNG") -> {
                    appendConsonant("জ্ঞ"); i += 3; continue
                }
                startsWith("sht") || startsWith("ShT") || startsWith("shT") || startsWith("Sht") -> {
                    appendConsonant("ষ্ট"); i += 3; continue
                }
                startsWith("cch") || startsWith("Cch") -> {
                    appendConsonant("চ্ছ"); i += 3; continue
                }
                startsWith("chh") || startsWith("Chh") -> {
                    appendConsonant("ছ"); i += 3; continue
                }
                startsWith("tth") -> {
                    val nextCh = input.getOrNull(i + 3)
                    if (nextCh != null && isVowelStartChar(nextCh)) {
                        appendConsonant("ত্থ")
                    } else {
                        appendModifier("ৎ")
                    }
                    i += 3; continue
                }
            }

            // 2-char sequences
            when {
                startsWith("OI") -> {
                    appendVowel("ঐ", "ৈ"); i += 2; continue
                }
                startsWith("OU") -> {
                    appendVowel("ঔ", "ৌ"); i += 2; continue
                }
                startsWith("ee") -> {
                    appendVowel("ঈ", "ী"); i += 2; continue
                }
                startsWith("oo") -> {
                    appendVowel("উ", "ু"); i += 2; continue
                }
                startsWith("t`") -> {
                    appendModifier("ৎ"); i += 2; continue
                }
                startsWith("^^") -> {
                    appendModifier("ঁ"); i += 2; continue
                }
                startsWith("..") -> {
                    appendModifier("।"); i += 2; continue
                }
                startsWith(",,") -> {
                    out.append('\u09CD')
                    canTakeKar = false
                    canFormConjunct = false
                    i += 2; continue
                }
                startsWith("gg") || startsWith("Gg") -> {
                    appendConsonant("জ্ঞ"); i += 2; continue
                }
                startsWith("Ng") -> {
                    appendConsonant("ঙ"); i += 2; continue
                }
                startsWith("NG") -> {
                    appendConsonant("ঞ"); i += 2; continue
                }
                startsWith("ng") -> {
                    appendModifier("ং"); i += 2; continue
                }
                startsWith("Rh") -> {
                    appendConsonant("ঢ়"); i += 2; continue
                }
                startsWith("kh") || startsWith("Kh") -> {
                    appendConsonant("খ"); i += 2; continue
                }
                startsWith("gh") || startsWith("Gh") -> {
                    appendConsonant("ঘ"); i += 2; continue
                }
                startsWith("ch") || startsWith("Ch") -> {
                    appendConsonant("ছ"); i += 2; continue
                }
                startsWith("jh") || startsWith("Jh") -> {
                    appendConsonant("ঝ"); i += 2; continue
                }
                startsWith("Th") -> {
                    appendConsonant("ঠ"); i += 2; continue
                }
                startsWith("Dh") -> {
                    appendConsonant("ঢ"); i += 2; continue
                }
                startsWith("th") -> {
                    appendConsonant("থ"); i += 2; continue
                }
                startsWith("dh") -> {
                    appendConsonant("ধ"); i += 2; continue
                }
                startsWith("ph") || startsWith("Ph") -> {
                    appendConsonant("ফ"); i += 2; continue
                }
                startsWith("bh") || startsWith("Bh") -> {
                    appendConsonant("ভ"); i += 2; continue
                }
                startsWith("sh") -> {
                    appendConsonant("শ"); i += 2; continue
                }
                startsWith("Sh") -> {
                    appendConsonant("ষ"); i += 2; continue
                }
            }

            // 1-char sequences
            when (val ch = input[i]) {
                // Force conjunct break / vowel separator
                '`' -> {
                    canTakeKar = false
                    canFormConjunct = false
                }

                // Vowels
                'o' -> appendVowel("অ", "")
                'O' -> appendVowel("ও", "ো")
                'a', 'A' -> appendVowel("আ", "া")
                'i' -> appendVowel("ই", "ি")
                'I' -> appendVowel("ঈ", "ী")
                'u' -> appendVowel("উ", "ু")
                'U' -> appendVowel("ঊ", "ূ")
                'e', 'E' -> appendVowel("এ", "ে")

                // Consonants
                'k', 'K', 'q', 'Q' -> appendConsonant("ক")
                'g', 'G' -> appendConsonant("গ")
                'c', 'C' -> appendConsonant("চ")
                'j', 'J' -> appendConsonant("জ")
                'T' -> appendConsonant("ট")
                'D' -> appendConsonant("ড")
                'N' -> appendConsonant("ণ")
                't' -> appendConsonant("ত")
                'd' -> appendConsonant("দ")
                'n' -> appendConsonant("ন")
                'p', 'P' -> appendConsonant("প")
                'f', 'F' -> appendConsonant("ফ")
                'b', 'B' -> appendConsonant("ব")
                'v', 'V' -> appendConsonant("ভ")
                'm', 'M' -> appendConsonant("ম")
                'z', 'Z' -> appendConsonant("য")
                'r' -> appendConsonant("র")
                'l', 'L' -> appendConsonant("ল")
                'S' -> appendConsonant("ষ")
                's' -> appendConsonant("স")
                'h' -> appendConsonant("হ")
                'R' -> appendConsonant("ড়")
                'Y' -> appendNonConjunctConsonant("য়")
                'y' -> {
                    if (canFormConjunct) {
                        // y-phala (্য) attaches to preceding consonant with hasanta
                        appendConsonant("য")
                    } else {
                        appendNonConjunctConsonant("য়")
                    }
                }
                'w', 'W' -> {
                    if (canFormConjunct) {
                        // w/b-phala (্ব) after consonant (e.g. bishwo -> বিশ্ব, swadhin -> স্বাধীন)
                        appendConsonant("ব")
                    } else {
                        appendModifier("ও")
                    }
                }
                'x', 'X' -> {
                    appendConsonant("ক")
                    appendConsonant("স")
                }
                'H' -> appendModifier("ঃ")

                // Bengali numerals
                in '0'..'9' -> {
                    val bengaliDigit = ('\u09E6'.code + (ch.code - '0'.code)).toChar()
                    appendModifier(bengaliDigit.toString())
                }

                // Period between digits remains decimal point; otherwise literal '.'
                '.' -> {
                    appendModifier(".")
                }

                // Other punctuation / symbols pass through verbatim
                else -> appendModifier(ch.toString())
            }
            i++
        }

        return out.toString()
    }
}

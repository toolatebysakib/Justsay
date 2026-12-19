package com.kotha.keyboard

import com.kotha.keyboard.bangla.BanglaPhoneticEngine
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class BanglaPhoneticEngineTest {

    @Test
    fun transliteratesCoreCommonWordsAccurately() {
        assertEquals("আমি", BanglaPhoneticEngine.transliterate("ami").primary)
        assertEquals("বাংলা", BanglaPhoneticEngine.transliterate("bangla").primary)
        assertEquals("কথা", BanglaPhoneticEngine.transliterate("kotha").primary)
        assertEquals("বাংলাদেশ", BanglaPhoneticEngine.transliterate("bangladesh").primary)

        val bhalobashi = BanglaPhoneticEngine.transliterate("bhalobashi")
        assertEquals("ভালোবাসি", bhalobashi.primary)
        assertTrue(bhalobashi.candidates.contains("ভালবাশি"))
        assertTrue(bhalobashi.candidates.contains("bhalobashi"))

        val dhonnobad = BanglaPhoneticEngine.transliterate("dhonnobad")
        assertEquals("ধন্যবাদ", dhonnobad.primary)
        assertTrue(dhonnobad.candidates.contains("ধন্নবাদ"))
        assertTrue(dhonnobad.candidates.contains("dhonnobad"))
    }

    @Test
    fun transliteratesConjunctsAndPhalas() {
        assertEquals("প্রথম", BanglaPhoneticEngine.transliterate("prothom").primary)
        assertEquals("ক্ষমা", BanglaPhoneticEngine.transliterate("kShoma").primary)
        assertEquals("ক্ষমা", BanglaPhoneticEngine.transliterate("kkhoma").primary)
        assertEquals("অঙ্গ", BanglaPhoneticEngine.transliterateRules("onggo"))
        assertEquals("অঙ্ক", BanglaPhoneticEngine.transliterateRules("ongko"))
        assertEquals("অন্ত", BanglaPhoneticEngine.transliterateRules("onto"))
        assertEquals("আনন্দ", BanglaPhoneticEngine.transliterateRules("anondo"))
        assertEquals("ব্যস্ত", BanglaPhoneticEngine.transliterateRules("byosto"))
        assertEquals("ব্যস্ত", BanglaPhoneticEngine.transliterate("byasto").primary)
        assertEquals("কর্ম", BanglaPhoneticEngine.transliterateRules("kormo"))
        assertEquals("বিশ্ব", BanglaPhoneticEngine.transliterateRules("bishwo"))
        assertEquals("বিজ্ঞান", BanglaPhoneticEngine.transliterateRules("biggan"))
        assertEquals("জ্ঞান", BanglaPhoneticEngine.transliterateRules("jNGan"))
        assertEquals("কষ্ট", BanglaPhoneticEngine.transliterateRules("koShTo"))
        assertEquals("হঠাৎ", BanglaPhoneticEngine.transliterateRules("hoThatth"))
        assertEquals("হয়নি", BanglaPhoneticEngine.transliterateRules("hoyni"))
    }

    @Test
    fun transliteratesVowelsVowelSignsAndModifiers() {
        assertEquals("আকাশ", BanglaPhoneticEngine.transliterateRules("akash"))
        assertEquals("কী", BanglaPhoneticEngine.transliterateRules("kI"))
        assertEquals("কূল", BanglaPhoneticEngine.transliterateRules("kUl"))
        assertEquals("কৃষক", BanglaPhoneticEngine.transliterateRules("krriShok"))
        assertEquals("কৈ", BanglaPhoneticEngine.transliterateRules("kOI"))
        assertEquals("কোথা", BanglaPhoneticEngine.transliterateRules("kOtha"))
        assertEquals("কৌ", BanglaPhoneticEngine.transliterateRules("kOU"))
        assertEquals("দুঃখ", BanglaPhoneticEngine.transliterateRules("duHkho"))
        assertEquals("চাঁদ", BanglaPhoneticEngine.transliterateRules("ca^^d"))
    }

    @Test
    fun transliteratesNumbersDariAndSupportsEnglishPassthrough() {
        assertEquals("০১৭১২৩৪৫৬৭৮", BanglaPhoneticEngine.transliterate("01712345678").primary)
        assertEquals("কথা।", BanglaPhoneticEngine.transliterate("kotha..").primary)

        val periodOptions = BanglaPhoneticEngine.transliterate("kotha.")
        assertTrue(periodOptions.candidates.contains("কথা।"))
        assertTrue(periodOptions.candidates.contains("কথা."))

        // URL & email passthrough
        assertEquals("https://kotha.app", BanglaPhoneticEngine.transliterate("https://kotha.app").primary)
        assertEquals("hello@kotha.app", BanglaPhoneticEngine.transliterate("hello@kotha.app").primary)

        // Raw English word always available as candidate in Bangla mode
        val whatsapp = BanglaPhoneticEngine.transliterate("WhatsApp")
        assertTrue(whatsapp.candidates.contains("WhatsApp"))
    }
}

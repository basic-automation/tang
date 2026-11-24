package dev.physics515.launcher;

import java.util.Locale;

/**
 * Call-recording file names: a line-for-line port of
 * launcher_core::recordings::{parse_name, split_stamp, phoneish, parse_any}
 * (number and "has a time stamp" only). Both sides test against
 * crates/core/src/rec_name_vectors.tsv. No Android dependencies.
 */
final class RecName {
    private RecName() {}

    /** What a name says: the caller's number ("" when none) and whether it carries a valid time stamp. */
    static final class Guess {
        final String number;
        final boolean stamped;
        Guess(String number, boolean stamped) { this.number = number; this.stamped = stamped; }
    }

    private static boolean digit(char c) { return c >= '0' && c <= '9'; }

    private static boolean digits(String s, int a, int b) {
        for (int i = a; i < b; i++) if (!digit(s.charAt(i))) return false;
        return true;
    }

    private static int num(String s, int a, int b) { return Integer.parseInt(s.substring(a, b)); }

    private static boolean valid(int mo, int d, int h, int mi, int s) {
        return mo >= 1 && mo <= 12 && d >= 1 && d <= 31 && h <= 23 && mi <= 59 && s <= 60;
    }

    /** Only phone-number characters, with at least 3 digits. */
    static boolean phoneish(String s) {
        int n = 0;
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (digit(c)) n++;
            else if (" +-()".indexOf(c) < 0) return false;
        }
        return n >= 3;
    }

    /** GrapheneOS `CallRecord_yyyyMMdd-HHmmss[_number].(m4a|amr|wav)`: the number, or null. */
    static String grapheneNumber(String file) {
        if (!file.startsWith("CallRecord_")) return null;
        String rest = file.substring(11);
        int dot = rest.lastIndexOf('.');
        if (dot < 0) return null;
        String ext = rest.substring(dot + 1).toLowerCase(Locale.ROOT);
        if (!ext.equals("m4a") && !ext.equals("amr") && !ext.equals("wav")) return null;
        String stem = rest.substring(0, dot);
        int us = stem.indexOf('_');
        String stamp = us < 0 ? stem : stem.substring(0, us);
        String number = us < 0 ? "" : stem.substring(us + 1);
        int dash = stamp.indexOf('-');
        if (dash < 0) return null;
        String date = stamp.substring(0, dash), clock = stamp.substring(dash + 1);
        if (date.length() != 8 || clock.length() != 6 || !digits(date, 0, 8) || !digits(clock, 0, 6)) return null;
        if (!valid(num(date, 4, 6), num(date, 6, 8), num(clock, 0, 2), num(clock, 2, 4), num(clock, 4, 6))) return null;
        return number;
    }

    private static boolean lead(String s, int at) { return at == 0 || !digit(s.charAt(at - 1)); }

    /** Start of a valid trailing time stamp, or -1 (split_stamp). */
    static int stampAt(String s) {
        int n = s.length();
        if (n >= 15 && digits(s, n - 6, n) && (s.charAt(n - 7) == '_' || s.charAt(n - 7) == '-') && digits(s, n - 15, n - 7) && lead(s, n - 15)) {
            int d = n - 15;
            return valid(num(s, d + 4, d + 6), num(s, d + 6, d + 8), num(s, n - 6, n - 4), num(s, n - 4, n - 2), num(s, n - 2, n)) ? d : -1;
        } else if (n >= 13 && digits(s, n - 6, n) && s.charAt(n - 7) == '_' && digits(s, n - 13, n - 7) && lead(s, n - 13)) {
            int d = n - 13;
            return valid(num(s, d + 2, d + 4), num(s, d + 4, d + 6), num(s, n - 6, n - 4), num(s, n - 4, n - 2), num(s, n - 2, n)) ? d : -1;
        } else if (n >= 14 && digits(s, n - 14, n) && lead(s, n - 14)) {
            int d = n - 14;
            return valid(num(s, d + 4, d + 6), num(s, d + 6, d + 8), num(s, d + 8, d + 10), num(s, d + 10, d + 12), num(s, d + 12, n)) ? d : -1;
        }
        return -1;
    }

    private static String trimEnd(String s) {
        int e = s.length();
        while (e > 0 && "_- ".indexOf(s.charAt(e - 1)) >= 0) e--;
        return s.substring(0, e);
    }

    /** null for non-audio names (parse_any). */
    static Guess parse(String file) {
        String g = grapheneNumber(file);
        if (g != null) return new Guess(g, true);
        int dot = file.lastIndexOf('.');
        if (dot < 0) return null;
        String ext = file.substring(dot + 1).toLowerCase(Locale.ROOT);
        switch (ext) {
            case "m4a": case "wav": case "amr": case "mp3": case "aac": case "3gp": case "ogg": case "opus": break;
            default: return null;
        }
        String stem = file.substring(0, dot).trim();
        for (String p : new String[] { "Call recording ", "Call_recording_" }) {
            if (stem.startsWith(p)) { stem = stem.substring(p.length()); break; }
        }
        int at = stampAt(stem);
        boolean stamped = at >= 0;
        String rest = (stamped ? trimEnd(stem.substring(0, at)) : stem).trim();
        if (rest.endsWith(")")) {
            String r = rest.substring(0, rest.length() - 1);
            int open = r.lastIndexOf('(');
            if (open >= 0 && phoneish(r.substring(open + 1))) return new Guess(r.substring(open + 1).trim(), stamped);
        }
        int amp = rest.lastIndexOf('@');
        if (amp >= 0 && phoneish(rest.substring(amp + 1))) return new Guess(rest.substring(amp + 1).trim(), stamped);
        if (phoneish(rest)) return new Guess(rest, stamped);
        return new Guess("", stamped);
    }

    /** A name a call recorder wrote: it carries a number or a time stamp. */
    static boolean isCallName(String file) {
        if (file == null || file.startsWith(".")) return false;
        Guess g = parse(file);
        return g != null && (g.stamped || !g.number.isEmpty());
    }

    /** Check against the shared vector file: `java RecName.java <tsv>` style harness. */
    static void main(String[] args) throws Exception {
        int bad = 0;
        for (String line : java.nio.file.Files.readAllLines(java.nio.file.Paths.get(args[0]))) {
            if (line.isEmpty() || line.startsWith("#")) continue;
            String[] c = line.split("\t", -1);
            Guess g = parse(c[0]);
            String got = g == null ? "-" : g.number + "\t" + (g.stamped ? "1" : "0");
            String want = c[2].equals("-") ? "-" : c[1] + "\t" + c[2];
            if (!got.equals(want)) { bad++; System.out.println("MISMATCH " + c[0] + " got [" + got + "] want [" + want + "]"); }
        }
        if (bad > 0) System.exit(1);
        System.out.println("ok");
    }
}

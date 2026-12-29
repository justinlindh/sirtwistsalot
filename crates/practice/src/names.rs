//! The names and numbers that cubers use for the cases, and what each of them looks like.
//!
//! Every case is held with the last layer on top, turned the way it is usually shown. The tests work out all
//! cases there can be from the cube itself, and check that each has exactly one entry here.

/// For each case, which pieces of the top change places. The piece at each place of a group belongs at the
/// next one, and the last at the first. B is the edge at the back, BL the corner at the back on the left.
#[rustfmt::skip]
pub const PLL: [(&str, &[&[&str]]); 21] = [
    ("Aa", &[&["BL", "BR", "FR"]]),
    ("Ab", &[&["BL", "FR", "BR"]]),
    ("E", &[&["BL", "FL"], &["BR", "FR"]]),
    ("F", &[&["B", "F"], &["BR", "FR"]]),
    ("Ga", &[&["B", "L", "R"], &["BL", "BR", "FL"]]),
    ("Gb", &[&["B", "R", "L"], &["BL", "FL", "BR"]]),
    ("Gc", &[&["R", "F", "L"], &["BL", "FL", "FR"]]),
    ("Gd", &[&["B", "L", "F"], &["BL", "BR", "FL"]]),
    ("H", &[&["B", "F"], &["R", "L"]]),
    ("Ja", &[&["B", "L"], &["BL", "BR"]]),
    ("Jb", &[&["R", "F"], &["BR", "FR"]]),
    ("Na", &[&["R", "L"], &["BR", "FL"]]),
    ("Nb", &[&["R", "L"], &["BL", "FR"]]),
    ("Ra", &[&["B", "L"], &["BR", "FR"]]),
    ("Rb", &[&["F", "L"], &["BR", "FR"]]),
    ("T", &[&["R", "L"], &["BR", "FR"]]),
    ("Ua", &[&["R", "L", "F"]]),
    ("Ub", &[&["R", "F", "L"]]),
    ("V", &[&["B", "R"], &["BL", "FR"]]),
    ("Y", &[&["B", "L"], &["BL", "FR"]]),
    ("Z", &[&["B", "R"], &["F", "L"]]),
];

/// For each case, the sides that show the top color, clockwise from the corner at the back on the left. So
/// the second letter belongs to the edge at the back, and U means that the piece already lies right.
#[rustfmt::skip]
pub const OLL: [(&str, &str); 57] = [
    ("1", "LBRRRFLL"), ("2", "LBBRFFLL"), ("3", "BBRRUFLL"), ("4", "LBURRFFL"),
    ("5", "BBRUUULL"), ("6", "LUUURFFL"), ("7", "BURRFFUU"), ("8", "UBBRRUFU"),
    ("9", "LUBRUFFU"), ("10", "BBURFULU"), ("11", "UBRRFULU"), ("12", "LBUURUFL"),
    ("13", "BBRUFFUU"), ("14", "LBBUUFFU"), ("15", "UBRUFFLU"), ("16", "LBUURFFU"),
    ("17", "UBBRUFLL"), ("18", "BBBRUFUL"), ("19", "UBURRFLL"), ("20", "UBURUFUL"),
    ("21", "LURURULU"), ("22", "LUBUFULU"), ("23", "UUUUFUFU"), ("24", "BUUUUUFU"),
    ("25", "LUUUFUUU"), ("26", "LUUURUFU"), ("27", "BURUFUUU"), ("28", "UUURUFUU"),
    ("29", "BUURUFFU"), ("30", "LURRUFUU"), ("31", "BUUUUFFL"), ("32", "UUBRFFUU"),
    ("33", "BBUUUFFU"), ("34", "LBRUUFUU"), ("35", "UBRUUUFL"), ("36", "UUBUUFLL"),
    ("37", "UURRUFFU"), ("38", "BUURRFUU"), ("39", "BBUURFUU"), ("40", "UBBUUFLU"),
    ("41", "BUBRUFUU"), ("42", "UBURFUFU"), ("43", "LUUUUFLL"), ("44", "LBUUUULL"),
    ("45", "LBUUUFLU"), ("46", "UURRRUUL"), ("47", "BURURFFL"), ("48", "LUBRFFLU"),
    ("49", "LUBUFFLL"), ("50", "BURRRFFU"), ("51", "LBBUFFLU"), ("52", "BURRRUFL"),
    ("53", "LURRRFLU"), ("54", "LURURFLL"), ("55", "LURRRULL"), ("56", "LBRURFLU"),
    ("57", "UBUUUFUU"),
];

/// For each case, where the corner and the edge are that belong in front on the right. First the sides that
/// show the corner's bottom, right and front color, then those that show the edge's front and right color.
/// In their places they would be DRF and FR.
#[rustfmt::skip]
pub const F2L: [(&str, &str, &str); 41] = [
    ("1", "FRU", "UR"), ("2", "RUF", "FU"), ("3", "FRU", "LU"), ("4", "RUF", "UB"),
    ("5", "FRU", "UB"), ("6", "RUF", "LU"), ("7", "FRU", "UL"), ("8", "RUF", "BU"),
    ("9", "FRU", "BU"), ("10", "RUF", "UL"), ("11", "FRU", "RU"), ("12", "RUF", "UF"),
    ("13", "FRU", "FU"), ("14", "RUF", "UR"), ("15", "FRU", "UF"), ("16", "RUF", "RU"),
    ("17", "UFR", "UR"), ("18", "UFR", "FU"), ("19", "UFR", "UB"), ("20", "UFR", "LU"),
    ("21", "UFR", "UL"), ("22", "UFR", "BU"), ("23", "UFR", "UF"), ("24", "UFR", "RU"),
    ("25", "DRF", "UR"), ("26", "DRF", "FU"), ("27", "FDR", "UR"), ("28", "RFD", "FU"),
    ("29", "FDR", "FU"), ("30", "RFD", "UR"), ("31", "UFR", "RF"), ("32", "UFR", "FR"),
    ("33", "FRU", "FR"), ("34", "RUF", "FR"), ("35", "FRU", "RF"), ("36", "RUF", "RF"),
    ("37", "DRF", "RF"), ("38", "FDR", "FR"), ("39", "RFD", "FR"), ("40", "FDR", "RF"),
    ("41", "RFD", "RF"),
];

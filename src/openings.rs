//! A small opening book: names for the player, first moves for the bots.
//! Lines that start with '!' are named but bots never choose them.

use crate::board::*;
use std::collections::HashMap;
use std::sync::LazyLock;

#[rustfmt::skip]
const LINES: &[(&str, &str)] = &[
    ("King's Pawn Opening", "e4"),
    ("Queen's Pawn Opening", "d4"),
    ("English Opening", "c4"),
    ("Réti Opening", "Nf3"),
    ("Open Game", "e4 e5"),
    ("King's Knight Opening", "e4 e5 Nf3"),
    ("Italian Game", "e4 e5 Nf3 Nc6 Bc4"),
    ("Italian Game: Giuoco Piano", "e4 e5 Nf3 Nc6 Bc4 Bc5 c3 Nf6 d3 d6 O-O O-O Re1 a6"),
    ("Italian Game: Classical", "e4 e5 Nf3 Nc6 Bc4 Bc5 c3 Nf6 d4 exd4 cxd4 Bb4+ Bd2 Bxd2+ Nbxd2 d5"),
    ("Evans Gambit", "e4 e5 Nf3 Nc6 Bc4 Bc5 b4 Bxb4 c3 Ba5 d4 exd4 O-O"),
    ("Two Knights Defense", "e4 e5 Nf3 Nc6 Bc4 Nf6"),
    ("Two Knights Defense: Modern", "e4 e5 Nf3 Nc6 Bc4 Nf6 d3 Be7 O-O O-O Re1 d6"),
    ("Two Knights Defense: Knight Attack", "e4 e5 Nf3 Nc6 Bc4 Nf6 Ng5 d5 exd5 Na5 Bb5+ c6 dxc6 bxc6"),
    ("!Fried Liver Attack", "e4 e5 Nf3 Nc6 Bc4 Nf6 Ng5 d5 exd5 Nxd5 Nxf7"),
    ("Hungarian Defense", "e4 e5 Nf3 Nc6 Bc4 Be7"),
    ("Ruy Lopez", "e4 e5 Nf3 Nc6 Bb5"),
    ("Ruy Lopez: Morphy Defense", "e4 e5 Nf3 Nc6 Bb5 a6 Ba4 Nf6 O-O"),
    ("Ruy Lopez: Closed", "e4 e5 Nf3 Nc6 Bb5 a6 Ba4 Nf6 O-O Be7 Re1 b5 Bb3 d6 c3 O-O h3"),
    ("Ruy Lopez: Open", "e4 e5 Nf3 Nc6 Bb5 a6 Ba4 Nf6 O-O Nxe4 d4 b5 Bb3 d5 dxe5 Be6"),
    ("Ruy Lopez: Exchange Variation", "e4 e5 Nf3 Nc6 Bb5 a6 Bxc6 dxc6 O-O f6 d4"),
    ("Ruy Lopez: Berlin Defense", "e4 e5 Nf3 Nc6 Bb5 Nf6 O-O Nxe4 d4 Nd6 Bxc6 dxc6 dxe5 Nf5"),
    ("Ruy Lopez: Berlin, Anti-Berlin", "e4 e5 Nf3 Nc6 Bb5 Nf6 d3 Bc5 c3 O-O O-O"),
    ("Scotch Game", "e4 e5 Nf3 Nc6 d4 exd4 Nxd4"),
    ("Scotch Game: Classical", "e4 e5 Nf3 Nc6 d4 exd4 Nxd4 Bc5 Be3 Qf6 c3 Nge7"),
    ("Scotch Game: Schmidt Variation", "e4 e5 Nf3 Nc6 d4 exd4 Nxd4 Nf6 Nc3 Bb4 Nxc6 bxc6 Bd3 d5"),
    ("Scotch Gambit", "e4 e5 Nf3 Nc6 d4 exd4 Bc4 Nf6"),
    ("Three Knights Opening", "e4 e5 Nf3 Nc6 Nc3"),
    ("Four Knights Game", "e4 e5 Nf3 Nc6 Nc3 Nf6 Bb5 Bb4 O-O O-O d3 d6"),
    ("Ponziani Opening", "e4 e5 Nf3 Nc6 c3 Nf6 d4"),
    ("Philidor Defense", "e4 e5 Nf3 d6 d4 exd4 Nxd4 Nf6 Nc3"),
    ("Petrov's Defense", "e4 e5 Nf3 Nf6 Nxe5 d6 Nf3 Nxe4 d4 d5 Bd3"),
    ("!Damiano Defense", "e4 e5 Nf3 f6"),
    ("!Latvian Gambit", "e4 e5 Nf3 f5"),
    ("!Elephant Gambit", "e4 e5 Nf3 d5"),
    ("Vienna Game", "e4 e5 Nc3 Nf6 f4 d5 fxe5 Nxe4"),
    ("Bishop's Opening", "e4 e5 Bc4 Nf6 d3 c6 Nf3"),
    ("King's Gambit", "e4 e5 f4"),
    ("King's Gambit Accepted", "e4 e5 f4 exf4 Nf3 g5 h4 g4 Ne5"),
    ("King's Gambit Declined", "e4 e5 f4 Bc5 Nf3 d6"),
    ("Center Game", "e4 e5 d4 exd4 Qxd4 Nc6 Qe3"),
    ("Danish Gambit", "e4 e5 d4 exd4 c3"),
    ("!Wayward Queen Attack", "e4 e5 Qh5"),
    ("!Napoleon Attack", "e4 e5 Qf3"),
    ("Sicilian Defense", "e4 c5"),
    ("Sicilian Defense: Open", "e4 c5 Nf3 d6 d4 cxd4 Nxd4 Nf6 Nc3"),
    ("Sicilian Defense: Najdorf", "e4 c5 Nf3 d6 d4 cxd4 Nxd4 Nf6 Nc3 a6 Be3 e5 Nb3 Be6"),
    ("Sicilian Defense: Najdorf, Main Line", "e4 c5 Nf3 d6 d4 cxd4 Nxd4 Nf6 Nc3 a6 Bg5 e6 f4 Be7 Qf3"),
    ("Sicilian Defense: Dragon", "e4 c5 Nf3 d6 d4 cxd4 Nxd4 Nf6 Nc3 g6 Be3 Bg7 f3 O-O Qd2 Nc6"),
    ("Sicilian Defense: Classical", "e4 c5 Nf3 d6 d4 cxd4 Nxd4 Nf6 Nc3 Nc6 Bg5 e6 Qd2"),
    ("Sicilian Defense: Scheveningen", "e4 c5 Nf3 d6 d4 cxd4 Nxd4 Nf6 Nc3 e6 Be2 Be7 O-O O-O"),
    ("Sicilian Defense: Sveshnikov", "e4 c5 Nf3 Nc6 d4 cxd4 Nxd4 Nf6 Nc3 e5 Ndb5 d6 Bg5 a6 Na3 b5"),
    ("Sicilian Defense: Accelerated Dragon", "e4 c5 Nf3 Nc6 d4 cxd4 Nxd4 g6 Nc3 Bg7 Be3 Nf6"),
    ("Sicilian Defense: Taimanov", "e4 c5 Nf3 e6 d4 cxd4 Nxd4 Nc6 Nc3 Qc7 Be3 a6"),
    ("Sicilian Defense: Kan", "e4 c5 Nf3 e6 d4 cxd4 Nxd4 a6 Bd3 Nf6 O-O"),
    ("Sicilian Defense: Moscow Variation", "e4 c5 Nf3 d6 Bb5+ Bd7 Bxd7+ Qxd7 O-O"),
    ("Sicilian Defense: Rossolimo", "e4 c5 Nf3 Nc6 Bb5 g6 O-O Bg7 Re1"),
    ("Sicilian Defense: Alapin", "e4 c5 c3 Nf6 e5 Nd5 d4 cxd4 Nf3 Nc6"),
    ("Sicilian Defense: Closed", "e4 c5 Nc3 Nc6 g3 g6 Bg2 Bg7 d3 d6"),
    ("Sicilian Defense: Smith-Morra Gambit", "e4 c5 d4 cxd4 c3 dxc3 Nxc3 Nc6 Nf3"),
    ("Sicilian Defense: Bowdler Attack", "e4 c5 Bc4"),
    ("French Defense", "e4 e6 d4 d5"),
    ("French Defense: Winawer", "e4 e6 d4 d5 Nc3 Bb4 e5 c5 a3 Bxc3+ bxc3 Ne7"),
    ("French Defense: Classical", "e4 e6 d4 d5 Nc3 Nf6 Bg5 Be7 e5 Nfd7 Bxe7 Qxe7"),
    ("French Defense: Tarrasch", "e4 e6 d4 d5 Nd2 Nf6 e5 Nfd7 Bd3 c5 c3 Nc6"),
    ("French Defense: Advance", "e4 e6 d4 d5 e5 c5 c3 Nc6 Nf3 Qb6"),
    ("French Defense: Exchange", "e4 e6 d4 d5 exd5 exd5 Nf3 Nf6 Bd3 Bd6 O-O O-O"),
    ("French Defense: Rubinstein", "e4 e6 d4 d5 Nc3 dxe4 Nxe4 Nd7 Nf3 Ngf6"),
    ("Caro-Kann Defense", "e4 c6 d4 d5"),
    ("Caro-Kann Defense: Classical", "e4 c6 d4 d5 Nc3 dxe4 Nxe4 Bf5 Ng3 Bg6 h4 h6 Nf3 Nd7"),
    ("Caro-Kann Defense: Advance", "e4 c6 d4 d5 e5 Bf5 Nf3 e6 Be2 c5"),
    ("Caro-Kann Defense: Exchange", "e4 c6 d4 d5 exd5 cxd5 Bd3 Nc6 c3 Nf6"),
    ("Caro-Kann Defense: Panov Attack", "e4 c6 d4 d5 exd5 cxd5 c4 Nf6 Nc3 e6 Nf3"),
    ("Caro-Kann Defense: Two Knights", "e4 c6 Nc3 d5 Nf3 Bg4 h3 Bxf3 Qxf3 e6"),
    ("Scandinavian Defense", "e4 d5"),
    ("Scandinavian Defense: Main Line", "e4 d5 exd5 Qxd5 Nc3 Qa5 d4 Nf6 Nf3 c6 Bc4 Bf5"),
    ("Scandinavian Defense: Modern", "e4 d5 exd5 Nf6 d4 Nxd5 Nf3 g6"),
    ("Pirc Defense", "e4 d6 d4 Nf6 Nc3 g6 Nf3 Bg7 Be2 O-O O-O"),
    ("Pirc Defense: Austrian Attack", "e4 d6 d4 Nf6 Nc3 g6 f4 Bg7 Nf3 O-O"),
    ("Modern Defense", "e4 g6 d4 Bg7 Nc3 d6"),
    ("Alekhine's Defense", "e4 Nf6 e5 Nd5 d4 d6 Nf3 Bg4 Be2 e6"),
    ("!Nimzowitsch Defense", "e4 Nc6"),
    ("!Owen's Defense", "e4 b6"),
    ("!St. George Defense", "e4 a6"),
    ("Closed Game", "d4 d5"),
    ("Queen's Gambit", "d4 d5 c4"),
    ("Queen's Gambit Declined", "d4 d5 c4 e6 Nc3 Nf6 Bg5 Be7 e3 O-O Nf3 h6 Bh4 b6"),
    ("Queen's Gambit Declined: Exchange", "d4 d5 c4 e6 Nc3 Nf6 cxd5 exd5 Bg5 Be7 e3 O-O Bd3 Nbd7"),
    ("Queen's Gambit Declined: Three Knights", "d4 d5 c4 e6 Nf3 Nf6 Nc3 Be7 Bf4 O-O e3"),
    ("Tarrasch Defense", "d4 d5 c4 e6 Nc3 c5 cxd5 exd5 Nf3 Nc6 g3 Nf6"),
    ("Queen's Gambit Accepted", "d4 d5 c4 dxc4 Nf3 Nf6 e3 e6 Bxc4 c5 O-O a6"),
    ("Slav Defense", "d4 d5 c4 c6 Nf3 Nf6 Nc3 dxc4 a4 Bf5 e3 e6 Bxc4 Bb4"),
    ("Semi-Slav Defense", "d4 d5 c4 c6 Nf3 Nf6 Nc3 e6 e3 Nbd7 Bd3 dxc4 Bxc4 b5"),
    ("Slav Defense: Exchange", "d4 d5 c4 c6 cxd5 cxd5 Nc3 Nf6 Nf3 Nc6 Bf4"),
    ("!Albin Countergambit", "d4 d5 c4 e5"),
    ("Chigorin Defense", "d4 d5 c4 Nc6"),
    ("London System", "d4 d5 Bf4 Nf6 e3 c5 c3 Nc6 Nd2 e6 Ngf3 Bd6 Bg3 O-O"),
    ("London System", "d4 d5 Nf3 Nf6 Bf4 c5 e3 Nc6"),
    ("London System", "d4 Nf6 Bf4 g6 Nc3 d5 e3 Bg7"),
    ("Colle System", "d4 d5 Nf3 Nf6 e3 e6 Bd3 c5 c3"),
    ("Blackmar-Diemer Gambit", "d4 d5 e4"),
    ("Indian Defense", "d4 Nf6"),
    ("Trompowsky Attack", "d4 Nf6 Bg5 e6 e4 h6 Bxf6 Qxf6"),
    ("Nimzo-Indian Defense", "d4 Nf6 c4 e6 Nc3 Bb4"),
    ("Nimzo-Indian Defense: Rubinstein", "d4 Nf6 c4 e6 Nc3 Bb4 e3 O-O Bd3 d5 Nf3 c5 O-O"),
    ("Nimzo-Indian Defense: Classical", "d4 Nf6 c4 e6 Nc3 Bb4 Qc2 O-O a3 Bxc3+ Qxc3 b6"),
    ("Queen's Indian Defense", "d4 Nf6 c4 e6 Nf3 b6 g3 Bb7 Bg2 Be7 O-O O-O"),
    ("Bogo-Indian Defense", "d4 Nf6 c4 e6 Nf3 Bb4+ Bd2 Qe7"),
    ("Catalan Opening", "d4 Nf6 c4 e6 g3 d5 Bg2 Be7 Nf3 O-O O-O dxc4 Qc2 a6"),
    ("King's Indian Defense", "d4 Nf6 c4 g6 Nc3 Bg7"),
    ("King's Indian Defense: Classical", "d4 Nf6 c4 g6 Nc3 Bg7 e4 d6 Nf3 O-O Be2 e5 O-O Nc6 d5 Ne7"),
    ("King's Indian Defense: Sämisch", "d4 Nf6 c4 g6 Nc3 Bg7 e4 d6 f3 O-O Be3 e5"),
    ("King's Indian Defense: Fianchetto", "d4 Nf6 c4 g6 Nf3 Bg7 g3 O-O Bg2 d6 O-O Nbd7"),
    ("Grünfeld Defense", "d4 Nf6 c4 g6 Nc3 d5"),
    ("Grünfeld Defense: Exchange", "d4 Nf6 c4 g6 Nc3 d5 cxd5 Nxd5 e4 Nxc3 bxc3 Bg7 Nf3 c5"),
    ("Grünfeld Defense: Russian", "d4 Nf6 c4 g6 Nc3 d5 Nf3 Bg7 Qb3 dxc4 Qxc4 O-O e4"),
    ("Modern Benoni", "d4 Nf6 c4 c5 d5 e6 Nc3 exd5 cxd5 d6 e4 g6 Nf3 Bg7"),
    ("Benko Gambit", "d4 Nf6 c4 c5 d5 b5 cxb5 a6"),
    ("Budapest Gambit", "d4 Nf6 c4 e5 dxe5 Ng4"),
    ("Old Indian Defense", "d4 Nf6 c4 d6 Nc3 e5"),
    ("Dutch Defense", "d4 f5"),
    ("Dutch Defense: Leningrad", "d4 f5 g3 Nf6 Bg2 g6 Nf3 Bg7 O-O O-O c4 d6"),
    ("Dutch Defense: Stonewall", "d4 f5 c4 Nf6 g3 e6 Bg2 d5 Nf3 c6 O-O Bd6"),
    ("!Englund Gambit", "d4 e5"),
    ("Queen's Pawn: Modern Defense", "d4 g6"),
    ("English Opening: Symmetrical", "c4 c5 Nf3 Nf6 Nc3 Nc6 g3 g6 Bg2 Bg7 O-O O-O"),
    ("English Opening: Reversed Sicilian", "c4 e5 Nc3 Nf6 Nf3 Nc6 g3 d5 cxd5 Nxd5 Bg2 Nb6"),
    ("English Opening: Anglo-Indian", "c4 Nf6 Nc3 e6 e4 d5 e5"),
    ("English Opening: Agincourt Defense", "c4 e6 Nf3 d5 g3 Nf6 Bg2 Be7 O-O O-O"),
    ("Réti Opening", "Nf3 d5 c4 e6 g3 Nf6 Bg2 Be7 O-O O-O"),
    ("King's Indian Attack", "Nf3 d5 g3 Nf6 Bg2 c6 O-O Bg4 d3 Nbd7"),
    ("Zukertort Opening", "Nf3 Nf6"),
    ("Bird's Opening", "f4 d5 Nf3 Nf6 e3 g6"),
    ("Larsen's Opening", "b3 e5 Bb2 Nc6 e3 Nf6"),
    ("King's Fianchetto Opening", "g3 d5 Bg2 Nf6"),
    ("Van Geet Opening", "Nc3 d5"),
    ("!Polish Opening", "b4"),
    ("!Grob Opening", "g4"),
    ("!Van 't Kruijs Opening", "e3"),
    ("!Mieses Opening", "d3"),
    ("!Barnes Opening", "f3"),
    ("!Kádas Opening", "h4"),
    ("!Ware Opening", "a4"),
    ("!Anderssen's Opening", "a3"),
    ("!Clemenz Opening", "h3"),
    ("!Saragossa Opening", "c3"),
];

struct Book {
    names: HashMap<u64, &'static str>,
    /// Position key -> good continuations (repeated when several lines share them).
    moves: HashMap<u64, Vec<Move>>,
    /// Positions reached by recommended lines.
    known: HashMap<u64, ()>,
}

static BOOK: LazyLock<Book> = LazyLock::new(|| {
    let mut b = Book { names: HashMap::new(), moves: HashMap::new(), known: HashMap::new() };
    for (name, line) in LINES {
        let (name, offbeat) = name.strip_prefix('!').map_or((*name, false), |n| (n, true));
        let mut p = Position::start();
        for san in line.split(' ') {
            let m = p.parse_san(san).unwrap_or_else(|| panic!("opening '{name}': bad move {san}"));
            if !offbeat {
                b.moves.entry(p.key).or_default().push(m);
            }
            p = p.make(m);
            if !offbeat {
                b.known.insert(p.key, ());
            }
        }
        b.names.entry(p.key).or_insert(name);
    }
    b
});

/// Name of this exact position, if it is a named opening.
pub fn name(p: &Position) -> Option<&'static str> {
    BOOK.names.get(&p.key).copied()
}
/// Is this position part of recommended opening theory?
pub fn is_known(p: &Position) -> bool {
    BOOK.known.contains_key(&p.key)
}
pub fn book_moves(p: &Position) -> &'static [Move] {
    BOOK.moves.get(&p.key).map_or(&[], |v| v)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_lines_are_legal() {
        assert!(BOOK.names.len() > 120);
        let mut p = Position::start();
        for m in ["d4", "Nf6", "c4", "g6", "Nc3", "d5"] {
            assert!(!book_moves(&p).is_empty());
            p = p.make(p.parse_san(m).unwrap());
        }
        assert_eq!(name(&p), Some("Grünfeld Defense"));
    }
}

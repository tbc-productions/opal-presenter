//! Each format, from small hand-made files with made-up words.

use super::*;

fn words(bible: &Bible, book: &str, chapter: u16, verse: u16) -> String {
    bible
        .book(book)
        .and_then(|b| b.chapters.iter().find(|c| c.number == chapter))
        .and_then(|c| c.verses.iter().find(|v| v.number == verse))
        .map_or_default(|v| v.text.clone())
}

const OSIS_CONTAINERS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<osis xmlns="http://www.bibletechnologies.net/2003/OSIS/namespace">
  <osisText osisIDWork="SMP" xml:lang="en">
    <header><work osisWork="SMP"><title>Sample Bible</title><rights>Public domain</rights></work></header>
    <div type="book" osisID="John">
      <title>The Gospel</title>
      <chapter osisID="John.3">
        <verse osisID="John.3.16">First words <note>a footnote</note>of the
          verse.</verse>
        <verse osisID="John.3.17">Second <hi type="italic">verse</hi>.</verse>
      </chapter>
    </div>
    <div type="book" osisID="Gen">
      <chapter osisID="Gen.1"><verse osisID="Gen.1.1">In the start.</verse></chapter>
    </div>
  </osisText>
</osis>"#;

const OSIS_MILESTONES: &str = r#"<osis xmlns="http://www.bibletechnologies.net/2003/OSIS/namespace">
  <osisText osisIDWork="MIL">
    <div type="book" osisID="Ps">
      <chapter sID="Ps.23" osisID="Ps.23"/>
      <p><verse sID="Ps.23.1" osisID="Ps.23.1"/>One verse
      <verse eID="Ps.23.1"/><verse sID="Ps.23.2" osisID="Ps.23.2"/>across</p>
      <p>two paragraphs.<verse eID="Ps.23.2"/></p>
      <chapter eID="Ps.23"/>
    </div>
  </osisText>
</osis>"#;

#[test]
fn reads_osis_verses_held_or_marked() {
    let bible = import(&[OSIS_CONTAINERS]).unwrap();
    assert_eq!(bible.info.name, "Sample Bible");
    assert_eq!(bible.info.abbreviation, "SMP");
    assert_eq!(bible.info.language.as_deref(), Some("en"));
    assert_eq!(bible.info.attribution.as_deref(), Some("Public domain"));
    // Genesis first, though the file has John first.
    assert_eq!(bible.books[0].id, "Gen");
    assert_eq!(words(&bible, "John", 3, 16), "First words of the verse.");
    assert_eq!(words(&bible, "John", 3, 17), "Second verse.");

    let marked = import(&[OSIS_MILESTONES]).unwrap();
    assert_eq!(words(&marked, "Ps", 23, 1), "One verse");
    assert_eq!(words(&marked, "Ps", 23, 2), "across two paragraphs.");
    assert_eq!(marked.books[0].name, "Psalms");
}

const ZEFANIA: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<XMLBIBLE biblename="Sample">
  <INFORMATION><title>Zefania Sample</title><identifier>ZEF</identifier><language>de</language></INFORMATION>
  <BIBLEBOOK bnumber="43" bname="Johannes">
    <CHAPTER cnumber="1">
      <VERS vnumber="1">Am <gr str="746">Anfang</gr> war das Wort.<NOTE>note</NOTE></VERS>
      <VERS vnumber="2">Zweiter Vers.</VERS>
    </CHAPTER>
  </BIBLEBOOK>
</XMLBIBLE>"#;

#[test]
fn reads_zefania() {
    let bible = import(&[ZEFANIA]).unwrap();
    assert_eq!(bible.info.name, "Zefania Sample");
    assert_eq!(bible.info.abbreviation, "ZEF");
    assert_eq!(bible.books[0].id, "John");
    assert_eq!(bible.books[0].name, "Johannes");
    assert_eq!(words(&bible, "John", 1, 1), "Am Anfang war das Wort.");
    assert_eq!(words(&bible, "John", 1, 2), "Zweiter Vers.");
}

const USX: &str = r#"<usx version="3.0">
  <book code="RUT" style="id">Sample</book>
  <para style="h">Ruth</para>
  <para style="mt1">The Book of Ruth</para>
  <chapter number="1" style="c" sid="RUT 1"/>
  <para style="s1">A heading</para>
  <para style="p"><verse number="1" style="v" sid="RUT 1:1"/>First verse<note caller="+" style="f">a note</note>.<verse eid="RUT 1:1"/>
  <verse number="2" style="v" sid="RUT 1:2"/>Second <char style="nd">Lord</char> verse</para>
  <para style="q1">goes on.<verse eid="RUT 1:2"/></para>
  <chapter eid="RUT 1"/>
  <chapter number="2" style="c"/>
  <para style="p"><verse number="1" style="v"/>Old style, no end marker.</para>
</usx>"#;

#[test]
fn reads_usx_books() {
    let bible = import(&[USX]).unwrap();
    assert_eq!(bible.books[0].id, "Ruth");
    assert_eq!(bible.books[0].name, "Ruth");
    assert_eq!(words(&bible, "Ruth", 1, 1), "First verse.");
    assert_eq!(words(&bible, "Ruth", 1, 2), "Second Lord verse goes on.");
    assert_eq!(words(&bible, "Ruth", 2, 1), "Old style, no end marker.");
}

#[test]
fn detects_and_refuses() {
    assert_eq!(detect(OSIS_CONTAINERS), Some(Format::Osis));
    assert_eq!(detect(ZEFANIA), Some(Format::Zefania));
    assert_eq!(detect(USX), Some(Format::Usx));
    assert_eq!(detect("<song/>"), None);
    assert_eq!(import(&["<song/>"]), Err(ImportError::NotABible));
    assert!(matches!(import(&["not xml"]), Err(ImportError::Xml(_))));
    assert_eq!(
        import(&["<XMLBIBLE><BIBLEBOOK bnumber=\"1\"/></XMLBIBLE>"]),
        Err(ImportError::NoVerses)
    );
}

#[test]
fn quotes_stay_attached_to_words_in_marked_up_formats() {
    let usx = r#"<usx version="3.0"><book code="GEN" style="id">x</book><chapter number="1" style="c"/><para style="p"><verse number="3" style="v"/>God said, “<char style="w" strong="H1">Let</char> there be light,” and <char style="wj">(<char style="nd">Lord</char>)</char>.<note caller="+" style="f">n</note></para></usx>"#;
    let bible = import(&[usx]).unwrap();
    assert_eq!(
        words(&bible, "Gen", 1, 3),
        "God said, “Let there be light,” and (Lord)."
    );

    let osis = r#"<osis xmlns="http://www.bibletechnologies.net/2003/OSIS/namespace"><osisText osisIDWork="Q"><div type="book" osisID="Gen"><chapter osisID="Gen.1"><verse osisID="Gen.1.3">God said, “<w lemma="a">Let</w> there be light,”<note>n</note> and <q>“<w>go</w>”</q>.</verse></chapter></div></osisText></osis>"#;
    let bible = import(&[osis]).unwrap();
    assert_eq!(
        words(&bible, "Gen", 1, 3),
        "God said, “Let there be light,” and “go”."
    );

    let zefania = r#"<XMLBIBLE biblename="Q"><BIBLEBOOK bnumber="1"><CHAPTER cnumber="1"><VERS vnumber="3">God said, “<STYLE css="x">Let</STYLE> there be light,”</VERS></CHAPTER></BIBLEBOOK></XMLBIBLE>"#;
    let bible = import(&[zefania]).unwrap();
    assert_eq!(
        words(&bible, "Gen", 1, 3),
        "God said, “Let there be light,”"
    );
}

/// A verse's words cut where paragraphs and lines of poetry start, each
/// piece with its kind's code (`-` for words carrying on from the verse
/// before).
fn lines(bible: &Bible, book: &str, chapter: u16, verse: u16) -> Vec<(String, String)> {
    let verse = bible
        .book(book)
        .and_then(|b| b.chapters.iter().find(|c| c.number == chapter))
        .and_then(|c| c.verses.iter().find(|v| v.number == verse))
        .expect("the verse");
    crate::bible::pieces(&verse.text, &verse.breaks)
        .into_iter()
        .map(|(kind, text)| {
            (
                kind.map_or_else(|| "-".to_owned(), BreakKind::code),
                text.to_owned(),
            )
        })
        .collect()
}

fn owned(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

#[test]
fn usfm_keeps_paragraphs_and_poetry() {
    let text = "\\id PSA\n\\c 23\n\\d A Psalm by David.\n\\q1\n\\v 1 Yahweh is my shepherd;\n\\q2 I shall lack nothing.\n\\q1\n\\v 2 He makes me lie down\n\\b\n\\q1\n\\v 3 He restores my soul.\n\\p\n\\v 4 ¶ Prose \\nb carries on.\n\\m \\v 5 Then this.\n";
    let bible = import(&[text]).unwrap();
    assert!(bible.info.paragraphs);
    assert_eq!(
        lines(&bible, "Ps", 23, 1),
        owned(&[
            ("q1", "Yahweh is my shepherd;"),
            ("q2", "I shall lack nothing.")
        ])
    );
    assert_eq!(
        lines(&bible, "Ps", 23, 2),
        owned(&[("q1", "He makes me lie down")])
    );
    // `\b` then `\q1`: the line of poetry wins.
    assert_eq!(
        lines(&bible, "Ps", 23, 3),
        owned(&[("q1", "He restores my soul.")])
    );
    // A printed ¶ marks a paragraph; `\nb` carries one on.
    assert_eq!(
        lines(&bible, "Ps", 23, 4),
        owned(&[("p", "Prose carries on.")])
    );
    assert_eq!(lines(&bible, "Ps", 23, 5), owned(&[("p", "Then this.")]));
}

#[test]
fn usx_keeps_paragraph_styles() {
    let bible = import(&[USX]).unwrap();
    assert_eq!(lines(&bible, "Ruth", 1, 1), owned(&[("p", "First verse.")]));
    assert_eq!(
        lines(&bible, "Ruth", 1, 2),
        owned(&[("-", "Second Lord verse"), ("q1", "goes on.")])
    );
}

#[test]
fn osis_keeps_paragraphs_lines_and_milestones() {
    let osis = r#"<osis xmlns="http://www.bibletechnologies.net/2003/OSIS/namespace"><osisText osisIDWork="P">
      <div type="book" osisID="Ps"><chapter osisID="Ps.23">
        <lg><l level="1"><verse osisID="Ps.23.1">The Lord is my shepherd;</verse></l></lg>
        <lg><l sID="a" level="1"/><verse sID="Ps.23.2" osisID="Ps.23.2"/>He makes me<l eID="a"/>
        <l sID="b" level="2"/>lie down.<l eID="b"/><verse eID="Ps.23.2"/></lg>
        <p sID="c"/><verse sID="Ps.23.3" osisID="Ps.23.3"/>Prose here.<verse eID="Ps.23.3"/><p eID="c"/>
        <verse osisID="Ps.23.4"><milestone type="x-p" marker="¶"/>The KJV's mark.</verse>
      </chapter></div></osisText></osis>"#;
    let bible = import(&[osis]).unwrap();
    assert_eq!(
        lines(&bible, "Ps", 23, 1),
        owned(&[("q1", "The Lord is my shepherd;")])
    );
    assert_eq!(
        lines(&bible, "Ps", 23, 2),
        owned(&[("q1", "He makes me"), ("q2", "lie down.")])
    );
    assert_eq!(lines(&bible, "Ps", 23, 3), owned(&[("p", "Prose here.")]));
    assert_eq!(
        lines(&bible, "Ps", 23, 4),
        owned(&[("p", "The KJV's mark.")])
    );
    // Paragraph containers around verses still mark them.
    let marked = import(&[OSIS_MILESTONES]).unwrap();
    assert_eq!(lines(&marked, "Ps", 23, 1), owned(&[("p", "One verse")]));
    assert_eq!(
        lines(&marked, "Ps", 23, 2),
        owned(&[("-", "across"), ("p", "two paragraphs.")])
    );
}

#[test]
fn zefania_keeps_paragraph_breaks() {
    let zefania = r#"<XMLBIBLE biblename="Q"><BIBLEBOOK bnumber="19"><CHAPTER cnumber="23">
      <VERS vnumber="1"><BR art="x-p"/>The Lord is my shepherd;<BR art="x-nl"/>I shall not want.</VERS>
      <VERS vnumber="2">He makes me lie down.</VERS>
    </CHAPTER></BIBLEBOOK></XMLBIBLE>"#;
    let bible = import(&[zefania]).unwrap();
    assert_eq!(
        lines(&bible, "Ps", 23, 1),
        owned(&[
            ("p", "The Lord is my shepherd;"),
            ("p", "I shall not want.")
        ])
    );
    assert_eq!(
        lines(&bible, "Ps", 23, 2),
        owned(&[("-", "He makes me lie down.")])
    );
}

#[test]
fn json_bibles_keep_paragraph_signs() {
    let json = r#"{"name": "J", "books": [{"number": 19, "name": "Psalms", "chapters": [{"number": 23, "verses": [
      {"number": 1, "text": "¶ The Lord is my shepherd;\nI shall not want."},
      {"number": 2, "text": "He makes me lie down.\n"}
    ]}]}]}"#;
    let bible = import(&[json]).unwrap();
    assert_eq!(
        lines(&bible, "Ps", 23, 1),
        owned(&[
            ("p", "The Lord is my shepherd;"),
            ("p", "I shall not want.")
        ])
    );
    assert_eq!(
        lines(&bible, "Ps", 23, 2),
        owned(&[("-", "He makes me lie down.")])
    );
}

#[test]
fn opensong_keeps_line_breaks() {
    let opensong = "<bible><b n=\"Psalms\"><c n=\"23\">\n<v n=\"1\">\nThe Lord is my shepherd;\nI shall not want.\n</v>\n<v n=\"2\">He makes me lie down.</v></c></b></bible>";
    let bible = import(&[opensong]).unwrap();
    assert_eq!(
        lines(&bible, "Ps", 23, 1),
        owned(&[
            ("-", "The Lord is my shepherd;"),
            ("p", "I shall not want.")
        ])
    );
    assert_eq!(
        lines(&bible, "Ps", 23, 2),
        owned(&[("-", "He makes me lie down.")])
    );
}

#[test]
fn bibles_without_marks_say_so() {
    let bible = import(&[ZEFANIA]).unwrap();
    assert!(!bible.info.paragraphs);
    assert!(
        bible
            .books
            .iter()
            .flat_map(|b| &b.chapters)
            .flat_map(|c| &c.verses)
            .all(|v| v.breaks.is_empty())
    );
}

/// What each format should give for Mark 12:28–31: the heading on 28, the
/// words of Jesus from “This is” to the end of 31, and a note after 30.
fn assert_mark_12(bible: &Bible) {
    let mark = bible.book("Mark").expect("Mark");
    let verses = &mark.chapters[0].verses;
    let [v28, v29, v30, v31] = &verses[..] else {
        panic!("{verses:?}");
    };
    assert_eq!(
        v28.headings,
        [Heading::new("s1", "The Greatest Commandment")]
    );
    assert!(v28.wj.is_empty(), "{v28:?}");
    let open = v29.text.find("This").unwrap();
    assert_eq!(v29.wj, [open..v29.text.len()], "{v29:?}");
    assert_eq!(v30.text, "Love the Lord your God.");
    assert_eq!(v30.wj, [0..v30.text.len()]);
    assert_eq!(
        v30.notes,
        [Note {
            at: v30.text.len(),
            text: "Deuteronomy 6:4–5".into()
        }]
    );
    assert_eq!(v31.text, "No other is greater.");
    assert_eq!(v31.wj, [0..v31.text.len()]);
    assert!(bible.info.words_of_jesus && bible.info.headings && bible.info.notes);
}

#[test]
fn usx_keeps_words_of_jesus_headings_and_notes() {
    let usx = r#"<usx version="3.0"><book code="MRK" style="id"/>
      <chapter number="12" style="c" sid="MRK 12"/>
      <para style="s1">The Greatest <char style="it">Commandment</char></para>
      <para style="r">(Deuteronomy 6:1–19)</para>
      <para style="p"><verse number="28" style="v" sid="MRK 12:28"/>Which is first?<verse eid="MRK 12:28"/>
      <verse number="29" style="v" sid="MRK 12:29"/>Jesus replied, <char style="wj">This is first.</char><verse eid="MRK 12:29"/>
      <verse number="30" style="v" sid="MRK 12:30"/><char style="wj">Love the Lord your God.</char><note caller="+" style="f"><char style="fr">12:30 </char><char style="xt">Deuteronomy 6:4–5</char></note><verse eid="MRK 12:30"/>
      <verse number="31" style="v" sid="MRK 12:31"/><char style="wj">No other is greater.</char><verse eid="MRK 12:31"/></para>
    </usx>"#;
    assert_mark_12(&import(&[usx]).unwrap());
}

#[test]
fn osis_keeps_words_of_jesus_headings_and_notes() {
    let osis = r#"<osis xmlns="http://www.bibletechnologies.net/2003/OSIS/namespace">
      <osisText osisIDWork="SMP"><div type="book" osisID="Mark"><chapter osisID="Mark.12">
        <title type="section">The Greatest Commandment</title>
        <verse osisID="Mark.12.28">Which is first?</verse>
        <verse osisID="Mark.12.29">Jesus replied, <q who="Jesus" sID="q1"/>This is first.</verse>
        <verse osisID="Mark.12.30">Love the Lord your God.<note type="crossReference">Deut 6</note><note>Deuteronomy 6:4–5</note></verse>
        <verse osisID="Mark.12.31">No other is greater.<q who="Jesus" eID="q1"/></verse>
      </chapter></div></osisText></osis>"#;
    assert_mark_12(&import(&[osis]).unwrap());
    // A quotation that holds its words.
    let held = r#"<osis xmlns="http://www.bibletechnologies.net/2003/OSIS/namespace">
      <osisText osisIDWork="SMP"><div type="book" osisID="John"><chapter osisID="John.11">
        <verse osisID="John.11.35">He said, <q who="Jesus" marker="">Come</q> then.</verse>
      </chapter></div></osisText></osis>"#;
    let bible = import(&[held]).unwrap();
    let verse = &bible.books[0].chapters[0].verses[0];
    let come = verse.text.find("Come").unwrap();
    assert_eq!(verse.wj, [come..come + 4]);
}

#[test]
fn zefania_keeps_words_of_jesus_headings_and_notes() {
    let zefania = r#"<XMLBIBLE biblename="Sample"><BIBLEBOOK bnumber="41"><CHAPTER cnumber="12">
      <CAPTION>The Greatest Commandment</CAPTION>
      <VERS vnumber="28">Which is first?</VERS>
      <VERS vnumber="29">Jesus replied, <STYLE css="color: red">This is first.</STYLE></VERS>
      <VERS vnumber="30"><STYLE css="color:#FF0000">Love the Lord your God.</STYLE><NOTE>Deuteronomy 6:4–5</NOTE></VERS>
      <VERS vnumber="31"><STYLE css="color:red">No other is greater.</STYLE></VERS>
    </CHAPTER></BIBLEBOOK></XMLBIBLE>"#;
    assert_mark_12(&import(&[zefania]).unwrap());
}

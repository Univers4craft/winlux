use super::lecture::{self, Options};
use super::*;

/// IStream minimal : QueryInterface (rend lui-même), AddRef, Release,
/// Read et Write.
#[repr(C)]
struct FakeStream {
    vt: *const (),
    data: Vec<u8>,
    pos: usize,
}

unsafe extern "win64" fn fs_qi(this: *mut FakeStream, _iid: *const Guid, out: *mut usize) -> i32 {
    *out = this as usize;
    S_OK
}
unsafe extern "win64" fn fs_ref(_this: *mut FakeStream) -> u32 {
    1
}
unsafe extern "win64" fn fs_read(
    this: *mut FakeStream,
    buf: *mut u8,
    n: u32,
    got: *mut u32,
) -> i32 {
    let s = &mut *this;
    let k = (n as usize).min(s.data.len() - s.pos);
    std::ptr::copy_nonoverlapping(s.data[s.pos..].as_ptr(), buf, k);
    s.pos += k;
    *got = k as u32;
    if k < n as usize {
        S_FALSE
    } else {
        S_OK
    }
}
unsafe extern "win64" fn fs_write(
    this: *mut FakeStream,
    buf: *const u8,
    n: u32,
    done: *mut u32,
) -> i32 {
    (*this)
        .data
        .extend_from_slice(std::slice::from_raw_parts(buf, n as usize));
    *done = n;
    S_OK
}

static FS_VT: VTable<5> = VTable([
    fs_qi as *const (),
    fs_ref as *const (),
    fs_ref as *const (),
    fs_read as *const (),
    fs_write as *const (),
]);

fn stream(bytes: &[u8]) -> Box<FakeStream> {
    Box::new(FakeStream {
        vt: FS_VT.ptr(),
        data: bytes.to_vec(),
        pos: 0,
    })
}

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe fn call<F: Copy>(obj: usize, index: usize) -> F {
    std::mem::transmute_copy(&method(obj, index))
}

unsafe fn string_at(obj: usize, index: usize) -> String {
    let f: unsafe extern "win64" fn(usize, *mut *const u16, *mut u32) -> i32 = call(obj, index);
    let mut p = std::ptr::null();
    let mut n = 0u32;
    assert_eq!(f(obj, &mut p, &mut n), S_OK);
    String::from_utf16_lossy(std::slice::from_raw_parts(p, n as usize))
}

fn kinds(text: &str) -> Vec<(u32, String, String)> {
    let (nodes, fault) = lecture::parse(text, Options::default());
    assert_eq!(fault, None, "{text}");
    nodes
        .into_iter()
        .map(|n| (n.kind, lecture::qualified(&n.prefix, &n.local), n.value))
        .collect()
}

#[test]
fn xmllite_lit_les_noeuds_d_un_document() {
    use lecture::*;
    let k =
        kinds("<?xml version=\"1.0\"?>\r\n<a x='1'><!--c--><b/>t&amp;u<![CDATA[<z>]]><?pi d?></a>");
    assert_eq!(
        k,
        vec![
            (XML_DECLARATION, "xml".into(), String::new()),
            (WHITESPACE, String::new(), "\n".into()),
            (ELEMENT, "a".into(), String::new()),
            (COMMENT, String::new(), "c".into()),
            (ELEMENT, "b".into(), String::new()),
            (TEXT, String::new(), "t&u".into()),
            (CDATA, String::new(), "<z>".into()),
            (PROCESSING_INSTRUCTION, "pi".into(), "d".into()),
            (END_ELEMENT, "a".into(), String::new()),
        ]
    );
}

#[test]
fn xmllite_resout_les_espaces_de_noms() {
    let (nodes, fault) = lecture::parse(
        "<r xmlns='urn:d' xmlns:p='urn:p'><p:e p:a='1' b='&#x41;&#66;'/></r>",
        Options::default(),
    );
    assert_eq!(fault, None);
    assert_eq!(nodes[0].ns, "urn:d");
    assert_eq!(nodes[0].attrs[0].ns, lecture::NS_XMLNS);
    assert_eq!(nodes[0].attrs[1].prefix, "xmlns");
    assert_eq!(nodes[0].attrs[1].local, "p");
    let e = &nodes[1];
    assert_eq!(
        (e.prefix.as_str(), e.local.as_str(), e.ns.as_str()),
        ("p", "e", "urn:p")
    );
    assert!(e.empty);
    assert_eq!(e.depth, 1);
    assert_eq!(e.attrs[0].ns, "urn:p");
    assert_eq!(e.attrs[1].ns, "");
    assert_eq!(e.attrs[1].value, "AB");
}

#[test]
fn xmllite_signale_les_documents_mal_formes() {
    let fault = |t: &str| lecture::parse(t, Options::default()).1.map(|f| f.hr);
    assert_eq!(fault("<a></b>"), Some(lecture::WC_E_ELEMENTMATCH));
    assert_eq!(fault("<a>"), Some(lecture::MX_E_INPUTEND));
    assert_eq!(fault(""), Some(lecture::MX_E_INPUTEND));
    assert_eq!(fault("<a/><b/>"), Some(lecture::WC_E_ROOTELEMENT));
    assert_eq!(
        fault("<a x='1' x='2'/>"),
        Some(lecture::WC_E_UNIQUEATTRIBUTE)
    );
    assert_eq!(fault("<p:a/>"), Some(lecture::NC_E_UNDECLAREDPREFIX));
    assert_eq!(fault("<a>&nbsp;</a>"), Some(lecture::WC_E_UNDECLAREDENTITY));
    assert_eq!(fault("<!DOCTYPE a><a/>"), Some(lecture::WC_E_DTDPROHIBITED));
    let dtd = Options {
        dtd: true,
        fragment: false,
    };
    assert_eq!(
        lecture::parse("<!DOCTYPE a SYSTEM 'x.dtd'><a/>", dtd).1,
        None
    );
    let frag = Options {
        dtd: false,
        fragment: true,
    };
    assert_eq!(lecture::parse("<a/>t<b/>", frag).1, None);
    // Position de l'erreur : ligne 2, sur le nom fautif.
    let f = lecture::parse("<a>\n  </b>", Options::default()).1.unwrap();
    assert_eq!((f.line, f.col), (2, 5));
}

#[test]
fn xmllite_decode_utf16_et_marques() {
    let utf16: Vec<u8> = [0xFF, 0xFE]
        .into_iter()
        .chain("<a>é</a>".encode_utf16().flat_map(u16::to_le_bytes))
        .collect();
    assert_eq!(lecture::decode(&utf16, false), "<a>é</a>");
    let bare: Vec<u8> = "<a/>".encode_utf16().flat_map(u16::to_le_bytes).collect();
    assert_eq!(lecture::decode(&bare, false), "<a/>");
    assert_eq!(lecture::decode(b"\xEF\xBB\xBF<a/>", false), "<a/>");
}

#[test]
fn xmllite_lecteur_com_parcourt_un_flux() {
    unsafe {
        let mut r = 0usize;
        assert_eq!(create_xml_reader(&IID_IXMLREADER, &mut r, 0), S_OK);
        let mut s =
            stream(b"<?xml version='1.0' encoding='utf-8'?><cfg v='2'><n>x&lt;y</n><e/></cfg>");
        let set_input: unsafe extern "win64" fn(usize, usize) -> i32 = call(r, 3);
        assert_eq!(set_input(r, &mut *s as *mut FakeStream as usize), S_OK);
        let read: unsafe extern "win64" fn(usize, *mut u32) -> i32 = call(r, 6);
        let first_attr: unsafe extern "win64" fn(usize) -> i32 = call(r, 8);
        let next_attr: unsafe extern "win64" fn(usize) -> i32 = call(r, 9);
        let by_name: unsafe extern "win64" fn(usize, *const u16, *const u16) -> i32 = call(r, 10);
        let to_element: unsafe extern "win64" fn(usize) -> i32 = call(r, 11);
        let is_empty: unsafe extern "win64" fn(usize) -> i32 = call(r, 20);
        let depth: unsafe extern "win64" fn(usize, *mut u32) -> i32 = call(r, 24);
        let is_eof: unsafe extern "win64" fn(usize) -> i32 = call(r, 25);
        let get_prop: unsafe extern "win64" fn(usize, u32, *mut isize) -> i32 = call(r, 4);
        let mut k = 0u32;
        let mut state = -1isize;
        get_prop(r, 5, &mut state);
        assert_eq!(state, 0);

        assert_eq!(read(r, &mut k), S_OK);
        assert_eq!(k, lecture::XML_DECLARATION);
        assert_eq!(first_attr(r), S_OK);
        assert_eq!(string_at(r, 14), "version");
        assert_eq!(next_attr(r), S_OK);
        assert_eq!(string_at(r, 16), "utf-8");
        assert_eq!(next_attr(r), S_FALSE);

        assert_eq!(read(r, &mut k), S_OK);
        assert_eq!(k, lecture::ELEMENT);
        assert_eq!(string_at(r, 12), "cfg");
        let (v, e) = (w("v"), w(""));
        assert_eq!(by_name(r, v.as_ptr(), e.as_ptr()), S_OK);
        assert_eq!(string_at(r, 16), "2");
        let mut d = 9;
        depth(r, &mut d);
        assert_eq!(d, 1);
        assert_eq!(to_element(r), S_OK);
        assert_eq!(to_element(r), S_FALSE);

        assert_eq!(read(r, &mut k), S_OK);
        assert_eq!(string_at(r, 14), "n");
        assert_eq!(read(r, &mut k), S_OK);
        assert_eq!(k, lecture::TEXT);
        // Lecture par morceaux, puis le reste par GetValue.
        let chunk: unsafe extern "win64" fn(usize, *mut u16, u32, *mut u32) -> i32 = call(r, 17);
        let mut buf = [0u16; 2];
        let mut got = 0u32;
        assert_eq!(chunk(r, buf.as_mut_ptr(), 2, &mut got), S_OK);
        assert_eq!(String::from_utf16_lossy(&buf[..got as usize]), "x<");
        assert_eq!(string_at(r, 16), "y");

        assert_eq!(read(r, &mut k), S_OK);
        assert_eq!(k, lecture::END_ELEMENT);
        assert_eq!(read(r, &mut k), S_OK);
        assert_eq!(string_at(r, 14), "e");
        assert_eq!(is_empty(r), 1);
        assert_eq!(read(r, &mut k), S_OK);
        assert_eq!(k, lecture::END_ELEMENT);
        assert_eq!(read(r, &mut k), S_FALSE);
        assert_eq!(k, lecture::NONE);
        assert_eq!(is_eof(r), 1);
        assert_eq!(read(r, &mut k), S_FALSE);
        let release: unsafe extern "win64" fn(usize) -> u32 = call(r, 2);
        assert_eq!(release(r), 0);
    }
}

#[test]
fn xmllite_lecteur_rend_l_erreur_au_bon_moment() {
    unsafe {
        let mut r = 0usize;
        create_xml_reader(&IID_IXMLREADER, &mut r, 0);
        let mut s = stream(b"<a><b></a>");
        let set_input: unsafe extern "win64" fn(usize, usize) -> i32 = call(r, 3);
        set_input(r, &mut *s as *mut FakeStream as usize);
        let read: unsafe extern "win64" fn(usize, *mut u32) -> i32 = call(r, 6);
        let line: unsafe extern "win64" fn(usize, *mut u32) -> i32 = call(r, 21);
        let mut k = 0;
        assert_eq!(read(r, &mut k), S_OK);
        assert_eq!(read(r, &mut k), S_OK);
        assert_eq!(read(r, &mut k), lecture::WC_E_ELEMENTMATCH);
        let mut l = 0;
        line(r, &mut l);
        assert_eq!(l, 1);
        let get_prop: unsafe extern "win64" fn(usize, u32, *mut isize) -> i32 = call(r, 4);
        let mut state = 0isize;
        get_prop(r, 5, &mut state);
        assert_eq!(state, 2);
        // Sans entrée : E_UNEXPECTED.
        let mut r2 = 0usize;
        create_xml_reader(&IID_IXMLREADER, &mut r2, 0);
        let read2: unsafe extern "win64" fn(usize, *mut u32) -> i32 = call(r2, 6);
        assert_eq!(read2(r2, &mut k), 0x8000_FFFFu32 as i32);
        assert_eq!(
            create_xml_reader(&IID_IXMLWRITER, &mut r2, 0),
            E_NOINTERFACE
        );
    }
}

#[test]
fn xmllite_redacteur_ecrit_un_document() {
    let mut x = Writer::default();
    x.start_document(1).unwrap();
    x.start_element(None, "root", Some("urn:r")).unwrap();
    x.attribute(None, "v", None, "a\"<b").unwrap();
    x.attribute(Some("xmlns"), "p", None, "urn:p").unwrap();
    x.element_string(Some("p"), "e", Some("urn:p"), Some("1 & 2"))
        .unwrap();
    x.start_element(None, "empty", None).unwrap();
    x.end_element().unwrap();
    x.start_element(None, "full", None).unwrap();
    x.full_end_element().unwrap();
    x.comment("c").unwrap();
    x.end_document().unwrap();
    assert_eq!(
        x.out,
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><root v=\"a&quot;&lt;b\" xmlns=\"urn:r\" \
         xmlns:p=\"urn:p\"><p:e>1 &amp; 2</p:e><empty /><full></full><!--c--></root>"
    );
    // Hors balise ouvrante, un attribut est refusé.
    assert_eq!(
        x.attribute(None, "a", None, "b"),
        Err(ecriture::WR_E_INVALIDACTION)
    );
    assert_eq!(x.end_element(), Err(ecriture::WR_E_INVALIDACTION));
    // Ce qui casserait le balisage est refusé.
    assert_eq!(
        x.start_element(None, "a><b", None),
        Err(ecriture::WC_E_NAMECHARACTER)
    );
    assert_eq!(x.comment("a--b"), Err(ecriture::E_INVALIDARG));
    assert_eq!(x.comment("a-"), Err(ecriture::E_INVALIDARG));
    assert_eq!(
        x.processing_instruction("pi", "x?>y"),
        Err(ecriture::E_INVALIDARG)
    );
    assert_eq!(
        x.doc_type("d", None, Some("a\"b"), None),
        Err(ecriture::E_INVALIDARG)
    );
}

#[test]
fn xmllite_redacteur_met_en_retrait() {
    let mut x = Writer::default();
    x.indent = true;
    x.start_document(0).unwrap();
    x.start_element(None, "a", None).unwrap();
    x.element_string(None, "b", None, Some("t")).unwrap();
    x.start_element(None, "c", None).unwrap();
    x.end_element().unwrap();
    x.end_document().unwrap();
    assert_eq!(
        x.out,
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n<a>\r\n  <b>t</b>\r\n  <c />\r\n</a>"
    );
}

#[test]
fn xmllite_redacteur_com_ecrit_dans_le_flux_et_recopie_un_lecteur() {
    unsafe {
        let mut wr = 0usize;
        assert_eq!(create_xml_writer(&IID_IXMLWRITER, &mut wr, 0), S_OK);
        let mut out = stream(b"");
        let set_output: unsafe extern "win64" fn(usize, usize) -> i32 = call(wr, 3);
        let set_prop: unsafe extern "win64" fn(usize, u32, isize) -> i32 = call(wr, 5);
        let start_el: unsafe extern "win64" fn(usize, *const u16, *const u16, *const u16) -> i32 =
            call(wr, 27);
        let write_node: unsafe extern "win64" fn(usize, usize, i32) -> i32 = call(wr, 20);
        let end_doc: unsafe extern "win64" fn(usize) -> i32 = call(wr, 14);
        // Sans sortie : refus.
        let a = w("a");
        assert_eq!(
            start_el(wr, std::ptr::null(), a.as_ptr(), std::ptr::null()),
            0x8000_FFFFu32 as i32
        );
        assert_eq!(set_output(wr, &mut *out as *mut FakeStream as usize), S_OK);
        set_prop(wr, 2, 0); // pas de marque d'ordre des octets
        assert_eq!(
            start_el(wr, std::ptr::null(), a.as_ptr(), std::ptr::null()),
            S_OK
        );

        let mut r = 0usize;
        create_xml_reader(&IID_IXMLREADER, &mut r, 0);
        let mut src = stream(b"<x k='1'><y>t</y></x>");
        let set_input: unsafe extern "win64" fn(usize, usize) -> i32 = call(r, 3);
        set_input(r, &mut *src as *mut FakeStream as usize);
        assert_eq!(write_node(wr, r, 0), S_OK);
        assert_eq!(end_doc(wr), S_OK);
        assert_eq!(
            String::from_utf8_lossy(&out.data),
            "<a><x k=\"1\"><y>t</y></x></a>"
        );

        // Sortie UTF-16 avec marque, par CreateXmlWriterOutputWithEncodingName.
        let mut out16 = stream(b"");
        let mut wrap = 0usize;
        let name = w("utf-16");
        assert_eq!(
            create_xml_writer_output_with_encoding_name(
                &mut *out16 as *mut FakeStream as usize,
                0,
                name.as_ptr(),
                &mut wrap
            ),
            S_OK
        );
        let mut wr2 = 0usize;
        create_xml_writer(&IID_IXMLWRITER, &mut wr2, 0);
        let set_output2: unsafe extern "win64" fn(usize, usize) -> i32 = call(wr2, 3);
        assert_eq!(set_output2(wr2, wrap), S_OK);
        let start_doc: unsafe extern "win64" fn(usize, u32) -> i32 = call(wr2, 26);
        start_doc(wr2, 0);
        let elem_string: unsafe extern "win64" fn(
            usize,
            *const u16,
            *const u16,
            *const u16,
            *const u16,
        ) -> i32 = call(wr2, 13);
        let v = w("é");
        elem_string(
            wr2,
            std::ptr::null(),
            a.as_ptr(),
            std::ptr::null(),
            v.as_ptr(),
        );
        let flush: unsafe extern "win64" fn(usize) -> i32 = call(wr2, 31);
        assert_eq!(flush(wr2), S_OK);
        let text = lecture::decode(&out16.data, false);
        assert_eq!(&out16.data[..2], &[0xFF, 0xFE]);
        assert_eq!(text, "<?xml version=\"1.0\" encoding=\"UTF-16\"?><a>é</a>");
    }
}

#[test]
fn xmllite_exporte_ses_fonctions() {
    let e = exports();
    for name in [
        "CreateXmlReader",
        "CreateXmlWriter",
        "CreateXmlReaderInputWithEncodingName",
        "CreateXmlWriterOutputWithEncodingCodePage",
    ] {
        assert!(e.contains_key(name), "{name}");
    }
}

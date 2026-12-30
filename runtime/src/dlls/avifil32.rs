//! AVIFIL32 minimale (#1139) : un programme qui l'importe se charge, mais
//! Winlux ne lit ni n'écrit de fichier AVI.
//!
//! TrackMania Nations Forever importe AVIFIL32 pour ses vidéos de replay
//! (lecture et export) ; sans ces fonctions, son exécutable ne se chargeait
//! pas. Les vieux ffmpeg l'importent aussi (avformat-54 de Hedgewars, #563).
//! Ici, ouvrir un fichier ou un flux échoue avec AVIERR_UNSUPPORTED (aucun
//! gestionnaire de fichier), un flux demandé manque (AVIERR_NODATA), la boîte
//! de compression est « annulée », et les fonctions sur un objet rendent
//! AVIERR_BADHANDLE : le programme voit un fichier illisible, comme sous
//! Windows avec un codec absent.

use crate::dlls::legacy_com::x86;

/// MAKE_AVIERR(e) = 0x80044000 + e (vfw.h) : 101, 108, 115 et 198.
const AVIERR_BADHANDLE: u32 = 0x8004_406C;
const AVIERR_UNSUPPORTED: u32 = 0x8004_4065;
const AVIERR_NODATA: u32 = 0x8004_4073;
const AVIERR_USERABORT: u32 = 0x8004_40C6;

/// Met NULL dans une case de pointeur (4 octets en x86, 8 en x64).
unsafe fn put_null(p: usize) {
    if p == 0 {
        return;
    }
    if x86() {
        (p as *mut u32).write_unaligned(0);
    } else {
        (p as *mut usize).write_unaligned(0);
    }
}

extern "win64" fn avi_file_init() {}
extern "win64" fn avi_file_exit() {}

/// AVIFileOpen(ppfile, name, mode, handler).
unsafe extern "win64" fn avi_file_open(
    out: usize,
    _name: usize,
    _mode: u32,
    _handler: usize,
) -> u32 {
    put_null(out);
    AVIERR_UNSUPPORTED
}
/// AVIStreamOpenFromFile(ppavi, name, type, param, mode, handler).
unsafe extern "win64" fn avi_stream_open_from_file(
    out: usize,
    _name: usize,
    _kind: u32,
    _param: i32,
    _mode: u32,
    _handler: usize,
) -> u32 {
    put_null(out);
    AVIERR_UNSUPPORTED
}
/// AVIFileAddRef / AVIFileRelease / AVIStreamAddRef / AVIStreamRelease :
/// aucun objet n'existe, le compte est 0.
extern "win64" fn avi_ref(_obj: usize) -> u32 {
    0
}
/// AVIFileInfo(pfile, info, size) / AVIStreamInfo(pavi, info, size).
extern "win64" fn avi_info(_obj: usize, _info: usize, _size: i32) -> u32 {
    AVIERR_BADHANDLE
}
/// AVIFileGetStream(pfile, ppavi, type, param).
unsafe extern "win64" fn avi_file_get_stream(
    _file: usize,
    out: usize,
    _kind: u32,
    _param: i32,
) -> u32 {
    put_null(out);
    AVIERR_NODATA
}
/// AVIFileCreateStream(pfile, ppavi, info).
unsafe extern "win64" fn avi_file_create_stream(_file: usize, out: usize, _info: usize) -> u32 {
    put_null(out);
    AVIERR_BADHANDLE
}
/// AVIStreamStart / AVIStreamLength : -1 en cas d'erreur.
extern "win64" fn avi_stream_long(_avi: usize) -> i32 {
    -1
}
/// AVIStreamSampleToTime / AVIStreamTimeToSample : -1 en cas d'erreur.
extern "win64" fn avi_stream_convert(_avi: usize, _v: i32) -> i32 {
    -1
}
/// AVIStreamBeginStreaming(pavi, start, end, rate).
extern "win64" fn avi_stream_begin_streaming(
    _avi: usize,
    _start: i32,
    _end: i32,
    _rate: i32,
) -> u32 {
    AVIERR_BADHANDLE
}
/// AVIStreamEndStreaming(pavi).
extern "win64" fn avi_stream_end_streaming(_avi: usize) -> u32 {
    AVIERR_BADHANDLE
}
/// AVIStreamGetFrameOpen(pavi, format) : NULL, pas de décodeur.
extern "win64" fn avi_stream_get_frame_open(_avi: usize, _format: usize) -> usize {
    0
}
/// AVIStreamGetFrame(pg, pos) : NULL.
extern "win64" fn avi_stream_get_frame(_pg: usize, _pos: i32) -> usize {
    0
}
/// AVIStreamGetFrameClose(pg).
extern "win64" fn avi_stream_get_frame_close(_pg: usize) -> u32 {
    AVIERR_BADHANDLE
}
/// AVIStreamRead(pavi, start, samples, buffer, cb, bytes, samples_read).
unsafe extern "win64" fn avi_stream_read(
    _avi: usize,
    _start: i32,
    _samples: i32,
    _buf: usize,
    _cb: i32,
    bytes: *mut i32,
    samples: *mut i32,
) -> u32 {
    for p in [bytes, samples] {
        if !p.is_null() {
            p.write_unaligned(0);
        }
    }
    AVIERR_BADHANDLE
}
/// AVIStreamReadFormat(pavi, pos, format, cb).
extern "win64" fn avi_stream_read_format(
    _avi: usize,
    _pos: i32,
    _format: usize,
    _cb: usize,
) -> u32 {
    AVIERR_BADHANDLE
}
/// AVIStreamWrite(pavi, start, samples, buffer, cb, flags, written, bytes).
#[allow(clippy::too_many_arguments)]
unsafe extern "win64" fn avi_stream_write(
    _avi: usize,
    _start: i32,
    _samples: i32,
    _buf: usize,
    _cb: i32,
    _flags: u32,
    written: *mut i32,
    bytes: *mut i32,
) -> u32 {
    for p in [written, bytes] {
        if !p.is_null() {
            p.write_unaligned(0);
        }
    }
    AVIERR_BADHANDLE
}
/// AVIStreamSetFormat(pavi, pos, format, cb).
extern "win64" fn avi_stream_set_format(_avi: usize, _pos: i32, _format: usize, _cb: i32) -> u32 {
    AVIERR_BADHANDLE
}
/// AVIMakeCompressedStream(ppcompressed, source, options, handler).
unsafe extern "win64" fn avi_make_compressed_stream(
    out: usize,
    _src: usize,
    _opts: usize,
    _handler: usize,
) -> u32 {
    put_null(out);
    AVIERR_BADHANDLE
}
/// AVISaveOptions(hwnd, flags, streams, ppavi, ppoptions) : FALSE, comme
/// si l'utilisateur avait annulé la boîte de compression.
extern "win64" fn avi_save_options(
    _hwnd: usize,
    _flags: u32,
    _n: i32,
    _avi: usize,
    _opts: usize,
) -> i32 {
    0
}
/// AVISaveOptionsFree(streams, ppoptions).
extern "win64" fn avi_save_options_free(_n: i32, _opts: usize) -> u32 {
    0
}
/// AVIFileEndRecord / AVIStreamCreate et autres créations : non pris en charge.
extern "win64" fn avi_user_abort(_obj: usize) -> u32 {
    AVIERR_USERABORT
}

pub fn exports() -> crate::dlls::Exports {
    crate::exports! {
        "AVIFileInit" => fn avi_file_init, "AVIFileExit" => fn avi_file_exit,
        "AVIFileOpenA" => fn avi_file_open, "AVIFileOpenW" => fn avi_file_open,
        "AVIStreamOpenFromFileA" => fn avi_stream_open_from_file,
        "AVIStreamOpenFromFileW" => fn avi_stream_open_from_file,
        "AVIFileAddRef" => fn avi_ref, "AVIFileRelease" => fn avi_ref,
        "AVIStreamAddRef" => fn avi_ref, "AVIStreamRelease" => fn avi_ref,
        "AVIFileInfoA" => fn avi_info, "AVIFileInfoW" => fn avi_info,
        "AVIStreamInfoA" => fn avi_info, "AVIStreamInfoW" => fn avi_info,
        "AVIFileGetStream" => fn avi_file_get_stream,
        "AVIFileCreateStreamA" => fn avi_file_create_stream,
        "AVIFileCreateStreamW" => fn avi_file_create_stream,
        "AVIStreamStart" => fn avi_stream_long, "AVIStreamLength" => fn avi_stream_long,
        "AVIStreamSampleToTime" => fn avi_stream_convert,
        "AVIStreamTimeToSample" => fn avi_stream_convert,
        "AVIStreamBeginStreaming" => fn avi_stream_begin_streaming,
        "AVIStreamEndStreaming" => fn avi_stream_end_streaming,
        "AVIStreamGetFrameOpen" => fn avi_stream_get_frame_open,
        "AVIStreamGetFrame" => fn avi_stream_get_frame,
        "AVIStreamGetFrameClose" => fn avi_stream_get_frame_close,
        "AVIStreamRead" => fn avi_stream_read, "AVIStreamReadFormat" => fn avi_stream_read_format,
        "AVIStreamWrite" => fn avi_stream_write, "AVIStreamSetFormat" => fn avi_stream_set_format,
        "AVIMakeCompressedStream" => fn avi_make_compressed_stream,
        "AVISaveOptions" => fn avi_save_options, "AVISaveOptionsFree" => fn avi_save_options_free,
        "AVIFileEndRecord" => fn avi_user_abort,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #1139 : les fonctions importées par TrackMania Nations Forever
    /// existent, et ouvrir un fichier échoue proprement.
    #[test]
    fn avifil32_minimale_1139() {
        let e = exports();
        for n in [
            "AVIStreamLength",
            "AVIStreamSampleToTime",
            "AVIStreamBeginStreaming",
            "AVIStreamGetFrameOpen",
            "AVIStreamTimeToSample",
            "AVIStreamInfoW",
            "AVIStreamGetFrame",
            "AVIStreamGetFrameClose",
            "AVIStreamEndStreaming",
            "AVIStreamRelease",
            "AVIFileRelease",
            "AVIFileExit",
            "AVIFileGetStream",
            "AVIFileInfoW",
            "AVIFileOpenW",
            "AVIFileInit",
            "AVIStreamWrite",
            "AVIStreamSetFormat",
            "AVIMakeCompressedStream",
            "AVISaveOptions",
            "AVIFileCreateStreamW",
            "AVIStreamStart",
        ] {
            assert!(e.contains_key(n), "{n}");
        }
        assert!(crate::dlls::lookup("avifil32", "AVIFileOpenW").is_some());
        let mut f: usize = 0x1234;
        unsafe {
            assert_eq!(
                avi_file_open(&mut f as *mut usize as usize, 0, 0, 0),
                AVIERR_UNSUPPORTED
            );
        }
        assert_eq!(f, 0);
        assert_eq!(avi_save_options(0, 0, 1, 0, 0), 0);
        assert_eq!(avi_stream_get_frame_open(0, 0), 0);
        assert_eq!(avi_stream_long(0), -1);
    }
}

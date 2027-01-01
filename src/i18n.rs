//! Messages that come from this side of the app. A code may carry a detail: "status:500".

pub fn text(code: &str, lang: &str) -> String {
    let (key, detail) = code.split_once(':').unwrap_or((code, ""));
    let (en, ar) = match key {
        "raw" => return detail.to_string(),
        "cancelled" => ("Stopped", "توقّف التحميل"),
        "changed" => ("The file changed on the server", "الملف تبدّل في السيرفر"),
        "denied" => (
            "The server refused the request. The link may have expired: start the download again from its page",
            "السيرفر رفض الطلب. الرابط يمكن انتهت صلاحيتو: عاود التحميل من الصفحة تاعو",
        ),
        "gone" => ("The file is no longer on the server", "الملف ما بقاش موجود في السيرفر"),
        "status" => ("The server answered with error", "السيرفر رجّع خطأ"),
        "net" => ("Connection problem:", "مشكل في الاتصال:"),
        "dropped" => ("The connection was lost", "الاتصال تقطع"),
        "disk" => ("Could not write to the disk:", "مشكل في الكتابة على القرص:"),
        "nospace" => ("Not enough free space on the disk", "ما بقاتش بلاصة كافية في القرص"),
        "webpage" => (
            "The server sent a web page instead of the file. Sign in to the site and try again",
            "السيرفر رجّع صفحة ويب في بلاصة الملف. سجّل الدخول في الموقع وعاود",
        ),
        "noytdlp" => (
            "yt-dlp was not found. It is needed for videos from websites",
            "برنامج yt-dlp ماهوش كاين، وهو اللازم لفيديوهات المواقع",
        ),
        "novideo" => ("No downloadable video was found on this page", "ما لقيناش فيديو يتحمّل في هذي الصفحة"),
        "drm" => ("This video is DRM protected and cannot be downloaded", "هذا الفيديو محمي بـ DRM، ما يقدرش يتحمّل"),
        "slowsite" => ("The site took too long to answer", "الموقع طوّل بزاف ما جاوبش"),
        "badurl" => ("The link must start with http, https or magnet", "الرابط لازم يبدا بـ http ولا https ولا magnet"),
        "badmagnet" => ("This magnet link is not valid", "رابط الماغنت هذا ماهوش صحيح"),
        "badtorrent" => ("This is not a valid torrent file", "هذا ماهوش ملف تورنت صحيح"),
        "nopeers" => (
            "Nobody who has this torrent was found. Try again later",
            "ما لقينا حتى واحد عندو هذا التورنت. عاود من بعد",
        ),
        "nofiles" => ("Choose at least one file", "اختار ملف واحد على الأقل"),
        "already" => ("This torrent is already in the list", "هذا التورنت راهو في القائمة"),
        "badfolder" => ("Choose a valid folder", "اختار مجلد صحيح"),
        "badtime" => ("Choose two different times", "اختار وقتين مختلفين"),
        "stopping" => ("The download is still stopping, try again in a moment", "التحميل مازال يتوقف، عاود بعد لحظة"),
        "cantdelete" => ("Could not delete the file:", "ما قدرناش نمسحو الملف:"),
        "missing" => ("That download is not in the list", "هذا التحميل ماهوش في القائمة"),
        "moved" => ("The file was moved or deleted", "الملف تنقل ولا تمسح"),
        "noextension" => ("The extension folder is missing next to the app", "مجلد extension ماهوش كاين بجنب التطبيق"),
        "tray_open" => ("Open Dz Download Manager", "حلّ Dz Download Manager"),
        "tray_quit" => ("Exit", "خروج"),
        _ => return code.to_string(),
    };
    let base = if lang == "ar" { ar } else { en };
    if detail.is_empty() {
        base.to_string()
    } else {
        format!("{base} {detail}")
    }
}

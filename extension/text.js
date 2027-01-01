// Both languages of the extension. It follows the language chosen in the app.
const TEXT = {
  en: {
    download: 'Download', hide: 'Hide this button', finding: 'Looking for qualities…', sending: 'Sending to the app…', started: 'Download started ✓', best: 'Best quality', mp3: 'Audio only (MP3)',
    reloaded: 'The extension was updated. Reload the page.', missing: 'The app is not connected. Open Dz Download Manager once and try again.', novideo: 'No video was found on this page', slow: 'No answer came back.', again: 'Try again',
    nolink: 'This has no direct link. Try the download button over the video.', ctx_link: 'Download link with Dz Download Manager', ctx_media: 'Download this with Dz Download Manager',
    look: 'Find video on this page', capture: 'Take over browser downloads', button: 'Show the button over videos', skip: 'Leave this site alone:', small: 'Ignore files smaller than', open: 'Open the app',
    on: 'Connected', closed: 'Connected, app closed', off: 'Not connected',
  },
  ar: {
    download: 'حمّل', hide: 'خبّي الزر', finding: 'راه يحوّس على الجودات…', sending: 'راه يبعثو للتطبيق…', started: 'بدا التحميل ✓', best: 'أحسن جودة', mp3: 'صوت برك (MP3)',
    reloaded: 'الإضافة تحدّثت. عاود حمّل الصفحة.', missing: 'التطبيق ماهوش مربوط. حلّ Dz Download Manager مرة وحدة وعاود.', novideo: 'ما لقيناش فيديو في هذي الصفحة', slow: 'ما جا حتى جواب.', again: 'عاود جرّب',
    nolink: 'هذا العنصر ما عندوش رابط مباشر. جرّب زر التحميل فوق الفيديو.', ctx_link: 'حمّل الرابط بـ Dz Download Manager', ctx_media: 'حمّل هذا بـ Dz Download Manager',
    look: 'حوّس على فيديو في هذي الصفحة', capture: 'التطبيق يحمّل في بلاصة المتصفح', button: 'بيّن الزر فوق الفيديوهات', skip: 'ما تمسّش تحميلات:', small: 'تجاهل الملفات الأصغر من', open: 'حلّ التطبيق',
    on: 'مربوط', closed: 'مربوط، والتطبيق مغلوق', off: 'ماهوش مربوط',
  },
};
let lang = 'en';
const t = key => TEXT[lang]?.[key] ?? TEXT.en[key];
const ready = chrome.storage.local.get({ lang: 'en' }).then(s => { lang = s.lang; });
chrome.storage.onChanged.addListener(c => { if (c.lang) lang = c.lang.newValue; });

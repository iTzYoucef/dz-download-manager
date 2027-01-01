// Toolbar and file icons: glossy, coloured shapes in the spirit of the classic ones.
const ICON_DEFS = `<svg width="0" height="0" style="position:absolute" aria-hidden="true"><defs>
${[['g', '#5fe0a0', '#0a8a4f'], ['b', '#7fd8ff', '#1173c9'], ['r', '#ff9a94', '#cf1f35'], ['y', '#ffe08a', '#ee9412'], ['s', '#d9e6ee', '#7690a3'], ['t', '#8ff0ea', '#0d8f9d'], ['p', '#c9b6ff', '#6c4bd6']]
    .map(([n, a, z]) => `<linearGradient id="i-${n}" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="${a}"/><stop offset="1" stop-color="${z}"/></linearGradient>`).join('')}
<linearGradient id="i-shine" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#fff" stop-opacity=".85"/><stop offset="1" stop-color="#fff" stop-opacity=".08"/></linearGradient>
</defs></svg>`;

const disc = (c, inner) => `<circle cx="20" cy="20" r="16" fill="url(#i-${c})"/>${inner}<path d="M6.5 17a13.6 13.6 0 0 1 27 0c-4 3-9 4-13.5 4S10.5 20 6.5 17z" fill="url(#i-shine)" opacity=".75"/>`;
const W = 'fill="#fff"', L = 'fill="none" stroke="#fff" stroke-width="3.2" stroke-linecap="round" stroke-linejoin="round"';
const BIN = `<path d="M10 13h20l-1.8 19.500a3.5 3.5 0 0 1-3.5 3H15.300a3.5 3.5 0 0 1-3.5-3z" fill="url(#i-s)"/><rect x="7" y="8.5" width="26" height="5" rx="2.5" fill="url(#i-s)"/><rect x="15.5" y="4.5" width="9" height="5" rx="2" fill="none" stroke="#7690a3" stroke-width="2"/><path d="M16 18l.8 12M24 18l-.8 12M20 18v12" stroke="#4d6778" stroke-width="1.8" stroke-linecap="round"/><path d="M11 14.500h18l-.6 6c-5 2-11.5 2-16.8 0z" fill="url(#i-shine)" opacity=".5"/>`;

const TOOL = {
  add: disc('b', `<ellipse cx="20" cy="20" rx="7" ry="16" fill="none" stroke="#fff" stroke-opacity=".6" stroke-width="1.5"/><path d="M4 20h32" stroke="#fff" stroke-opacity=".6" stroke-width="1.5"/>`) + `<circle cx="30" cy="30" r="8.5" fill="url(#i-g)" stroke="#fff" stroke-width="1.5"/><path d="M30 26v8M26 30h8" ${L} style="stroke-width:2.6"/>`,
  video: `<rect x="4" y="8" width="32" height="24" rx="5" fill="url(#i-p)"/><path d="M9 8v24M31 8v24" stroke="#fff" stroke-opacity=".75" stroke-width="2.4" stroke-dasharray="3 3"/><path d="M16.5 14.500v11l9-5.500z" ${W}/><path d="M4 18v-5a5 5 0 0 1 5-5h22a5 5 0 0 1 5 5v5c-9 3-23 3-32 0z" fill="url(#i-shine)" opacity=".5"/>`,
  resume: disc('g', `<path d="M15.5 12v16l13-8z" ${W}/>`),
  stop: disc('r', `<rect x="13.5" y="13.5" width="13" height="13" rx="2.5" ${W}/>`),
  resume_all: `<g transform="translate(9 0) scale(.78)" opacity=".7">${disc('g', '')}</g><g transform="translate(0 8) scale(.8)">${disc('g', `<path d="M15.5 12v16l13-8z" ${W}/>`)}</g>`,
  pause_all: `<g transform="translate(9 0) scale(.78)" opacity=".7">${disc('r', '')}</g><g transform="translate(0 8) scale(.8)">${disc('r', `<rect x="13" y="13" width="14" height="14" rx="2.5" ${W}/>`)}</g>`,
  delete: BIN,
  sweep: `<g transform="translate(-3 0)">${BIN}</g><circle cx="30" cy="30" r="8.5" fill="url(#i-g)" stroke="#fff" stroke-width="1.5"/><path d="M26 30.300l3 3 5-6" ${L} style="stroke-width:2.6"/>`,
  options: `<path d="M20 3.500l2.8.4 1 4.2 3.3 1.4 3.7-2.3 4 4-2.3 3.7 1.4 3.3 4.2 1v5.600l-4.2 1-1.4 3.3 2.3 3.7-4 4-3.7-2.3-3.3 1.4-1 4.200h-5.600l-1-4.2-3.3-1.4-3.7 2.3-4-4 2.3-3.7-1.4-3.3-4.2-1v-5.600l4.2-1 1.4-3.3-2.3-3.7 4-4 3.7 2.3 3.3-1.4 1-4.200z" transform="translate(1.1 1) scale(.945)" fill="url(#i-s)"/><circle cx="20" cy="20" r="6.5" fill="url(#i-b)"/><path d="M8 17C12 7 28 7 32 17c-7 3-17 3-24 0z" fill="url(#i-shine)" opacity=".5"/>`,
  torrent: `<path d="M6 21V9a14 14 0 0 1 28 0v12h-9V9a5 5 0 0 0-10 0v12z" transform="translate(0 5)" fill="url(#i-r)"/><path d="M6 21h9v7H6zM25 21h9v7h-9z" transform="translate(0 5)" fill="url(#i-s)"/><path d="M8 15a12 12 0 0 1 24-1c-7 4-17 4-24 1z" fill="url(#i-shine)" opacity=".5"/>`,
  scheduler: `<circle cx="20" cy="21" r="16" fill="url(#i-y)"/><circle cx="20" cy="21" r="11.8" fill="#fff"/><path d="M20 13.500V21l5 3.5" fill="none" stroke="#24485c" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round"/><path d="M8.5 5.500L4 10M31.5 5.500L36 10" stroke="#ee9412" stroke-width="3.5" stroke-linecap="round"/>`,
  browser: `<rect x="3" y="6" width="34" height="28" rx="6" fill="url(#i-t)"/><path d="M3 15h34v13a6 6 0 0 1-6 6H9a6 6 0 0 1-6-6z" fill="#fff" fill-opacity=".9"/><circle cx="9" cy="10.7" r="1.7" ${W}/><circle cx="14" cy="10.7" r="1.7" ${W}/><path d="M20 18v9m-4.5-4L20 27.5 24.5 23M14 31h12" fill="none" stroke="#0d8f9d" stroke-width="2.8" stroke-linecap="round" stroke-linejoin="round"/>`,
};
const toolIcon = n => `<svg viewBox="0 0 40 40" aria-hidden="true">${TOOL[n]}</svg>`;

const FILE = {
  video: ['p', '<path d="M8 8.500v6.500l5.5-3.200z" fill="#fff"/>'],
  audio: ['b', '<path d="M8.3 14.500V8l5-1v6.3" fill="none" stroke="#fff" stroke-width="1.4"/><circle cx="7.2" cy="14.6" r="1.5" fill="#fff"/><circle cx="12.2" cy="13.5" r="1.5" fill="#fff"/>'],
  archive: ['y', '<path d="M10 5v7" stroke="#fff" stroke-width="2" stroke-dasharray="1.5 1.2"/><rect x="8.3" y="12" width="3.4" height="3.6" rx="1" fill="#fff"/>'],
  program: ['g', '<rect x="5.8" y="7.5" width="8.4" height="7" rx="1.2" fill="none" stroke="#fff" stroke-width="1.4"/><path d="M6 9.800h8" stroke="#fff" stroke-width="1.4"/>'],
  document: ['r', '<path d="M6.5 8.500h7M6.5 11.300h7M6.5 14.100h4.5" stroke="#fff" stroke-width="1.4" stroke-linecap="round"/>'],
  image: ['t', '<path d="M5.5 15l3.3-4.5 2.2 2.7 1.5-1.7 2.3 3.500z" fill="#fff"/><circle cx="12.5" cy="8.5" r="1.3" fill="#fff"/>'],
  torrent: ['r', '<path d="M6.800 14V9.700a3.200 3.200 0 0 1 6.400 0V14" fill="none" stroke="#fff" stroke-width="2"/><path d="M5.800 15.800h2M12.200 15.800h2" stroke="#fff" stroke-width="1.400"/>'],
  other: ['s', '<path d="M7.5 11.500h5" stroke="#fff" stroke-width="1.6" stroke-linecap="round"/>'],
};
const fileIcon = c => {
  const [color, glyph] = FILE[c] || FILE.other;
  return `<svg viewBox="0 0 20 20" aria-hidden="true"><path d="M5 1h7l5 5v10.500A2.5 2.5 0 0 1 14.5 19h-9A2.5 2.5 0 0 1 3 16.500v-13A2.5 2.5 0 0 1 5 1z" fill="url(#i-${color})"/><path d="M12 1l5 5h-3.500A1.5 1.5 0 0 1 12 4.500z" fill="#fff" fill-opacity=".65"/>${glyph}</svg>`;
};
const FOLDER = `<svg viewBox="0 0 20 20" aria-hidden="true"><path d="M1.5 5A2 2 0 0 1 3.5 3h3.700l2 2h7.300a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z" fill="url(#i-y)"/><path d="M1.5 8.500h17V10c-5 1.5-12 1.5-17 0z" fill="#fff" fill-opacity=".45"/></svg>`;

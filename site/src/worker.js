// mediacentrum.timvanbergen.nl: de pagina (public/) en /download/{windows,mac}, die doorstuurt
// naar de nieuwste uitgave op GitHub.
const BASE = 'https://github.com/timmmmmmmmn/mediacentrum/releases/latest/download';
const FILES = { windows: 'Mediacentrum-Setup.exe', mac: 'Mediacentrum-mac.zip' };

export default {
  async fetch(req, env) {
    const m = new URL(req.url).pathname.match(/^\/download\/(windows|mac)\/?$/);
    if (m) return Response.redirect(`${BASE}/${FILES[m[1]]}`, 302);
    return env.ASSETS.fetch(req);
  },
};

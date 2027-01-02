// Runs the app against a local stand-in for YouTube: `npm run dev:fake-youtube`.
// Nothing reaches Google. The app gets its own identifier, so the installed app's
// account and history are left alone.
import { spawn } from "node:child_process";
import { createServer } from "node:http";

// How long each upload request takes, so there is time to watch or cancel it.
const DELAY_MS = Number(process.env.FAKE_DELAY_MS ?? 5000);
const sessions = new Map();
let count = 0;

const server = createServer(async (req, res) => {
  const url = new URL(req.url, `http://${req.headers.host}`);
  let size = 0;
  const chunks = [];
  for await (const chunk of req) {
    size += chunk.length;
    if (size < 1e6) chunks.push(chunk);
  }
  const reply = (status, body = {}, headers = {}) => {
    res.writeHead(status, { "content-type": "application/json", ...headers });
    res.end(JSON.stringify(body));
  };
  const route = `${req.method} ${url.pathname}`;

  if (route === "GET /o/oauth2/v2/auth") {
    const back = new URL(url.searchParams.get("redirect_uri"));
    back.search = new URLSearchParams({ code: "fake-code", state: url.searchParams.get("state") });
    return reply(302, {}, { location: back.href });
  }
  if (route === "POST /token") {
    return reply(200, { access_token: "fake", refresh_token: "fake", expires_in: 3600, token_type: "Bearer" });
  }
  if (route === "POST /upload/youtube/v3/videos") {
    const id = `fake-${++count}`;
    const { snippet } = JSON.parse(Buffer.concat(chunks));
    sessions.set(id, { title: snippet.title, received: 0 });
    console.log(`[fake youtube] ${id} starts: ${snippet.title}`);
    return reply(200, {}, { location: `${url.origin}/session/${id}` });
  }
  if (req.method === "PUT" && url.pathname.startsWith("/session/")) {
    const id = url.pathname.slice("/session/".length);
    const session = sessions.get(id);
    if (!session) return reply(404);
    const [, total] = req.headers["content-range"].split("/");
    await new Promise((resolve) => setTimeout(resolve, DELAY_MS));
    // A request the app gave up on (cancelled upload) never arrived.
    if (res.destroyed) return console.log(`[fake youtube] ${id} abandoned: ${session.title}`);
    session.received += size;
    if (session.received < Number(total)) {
      return reply(308, {}, session.received ? { range: `bytes=0-${session.received - 1}` } : {});
    }
    console.log(`[fake youtube] ${id} published: ${session.title} (${session.received} bytes)`);
    return reply(200, { id });
  }
  if (route === "GET /youtube/v3/videos") {
    const items = url.searchParams.get("id").split(",").filter((id) => sessions.has(id));
    return reply(200, { items: items.map((id) => ({ id, processingDetails: { processingStatus: "succeeded" } })) });
  }
  if (route === "GET /youtube/v3/channels") return reply(200, { items: [{ id: "UCfake" }] });
  if (route === "GET /youtube/v3/playlists") return reply(200, { items: [] });
  if (route === "POST /youtube/v3/playlistItems") return reply(200);
  console.log(`[fake youtube] not handled: ${route}`);
  reply(404);
});

server.listen(0, "127.0.0.1", () => {
  const { port } = server.address();
  console.log(`[fake youtube] listening on http://127.0.0.1:${port}`);
  // For a test that brings its own program.
  if (process.env.FAKE_ONLY) return;
  const app = spawn(
    "npm",
    ["run", "tauri", "dev", "--", "--config", '{"identifier":"com.maxencerobinet.yupload.devtest"}'],
    {
      stdio: "inherit",
      shell: process.platform === "win32",
      env: {
        ...process.env,
        YUPLOAD_FAKE_YOUTUBE_PORT: String(port),
        YOUTUBE_CLIENT_ID: "fake",
      },
    },
  );
  app.on("exit", (code) => process.exit(code ?? 0));
});

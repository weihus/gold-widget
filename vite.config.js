import { execFile } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vite';

const root = fileURLToPath(new URL('.', import.meta.url));

function nativeQuotePreview() {
  const pending = new Map();
  return {
    name: 'native-quote-preview',
    apply: 'serve',
    configureServer(server) {
      function api(mode, path) {
        server.middlewares.use(path, (request, response) => {
          const local = ['127.0.0.1', '::1', '::ffff:127.0.0.1'].includes(request.socket.remoteAddress);
          if (!local || request.headers['sec-fetch-site'] === 'cross-site') {
            response.writeHead(403).end();
            return;
          }
          if (request.method !== 'GET') {
            response.writeHead(405).end();
            return;
          }
          if (!pending.has(mode)) pending.set(mode, new Promise((resolve) => {
            execFile('cargo', ['run', '--quiet', '--locked', '--', mode], {
              cwd: root,
              timeout: 15_000,
            }, (error, stdout) => {
              if (error) {
                server.config.logger.error(`本地行情命令失败：${error.message}`);
                resolve(null);
              } else {
                resolve(stdout);
              }
            });
          }).finally(() => { pending.delete(mode); }));
          void pending.get(mode).then((json) => {
            if (json === null) {
              response.writeHead(503).end();
              return;
            }
            response.writeHead(200, { 'Content-Type': 'application/json', 'Cache-Control': 'no-store' });
            response.end(json);
          });
        });
      }
      api('--widget-json', '/__gold/quotes');
      api('--history-json', '/__gold/history');
    },
  };
}

export default defineConfig({
  plugins: [nativeQuotePreview()],
  build: { rollupOptions: { input: {
    widget: fileURLToPath(new URL('./index.html', import.meta.url)),
    settings: fileURLToPath(new URL('./settings.html', import.meta.url)),
  } } },
  server: { host: 'localhost', port: 1420, strictPort: true },
});

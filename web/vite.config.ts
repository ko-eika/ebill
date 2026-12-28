import { fileURLToPath, URL } from 'node:url'
import vue from '@vitejs/plugin-vue'
import { defineConfig, type Plugin } from 'vite'
import Components from 'unplugin-vue-components/vite'
import { NaiveUiResolver } from 'unplugin-vue-components/resolvers'

// https://vite.dev/config/
export default defineConfig(({ command }) => {
  // 构建产物用相对 base（同一份产物适配任意 BASE_PATH，后端注入 `<base href>`）；
  // 开发期仍以 /ebill/ 为前缀，走与线上相同的路径形态。
  const devBase = '/ebill/'
  const isDev = command === 'serve'
  const devPlugins: Plugin[] = isDev
    ? [
        {
          name: 'eika-bill-dev-base-path',
          transformIndexHtml(html) {
            return html.replace('<base href="/" />', `<base href="${devBase}" />`)
          },
          configureServer(server) {
            server.middlewares.use((req, res, next) => {
              if (req.url === '/' || req.url === '/index.html' || req.url === '/ebill') {
                res.statusCode = 302
                res.setHeader('Location', '/ebill/')
                res.end()
                return
              }
              next()
            })
          },
        },
      ]
    : []
  return {
    base: isDev ? devBase : './',
    plugins: [
      vue(),
      // Naive UI 组件按需自动引入：模板里用到的 NButton 等无需手动 import，
      // 只在实际使用处打包（naive-ui 是 CSS-in-JS，无样式文件需要引入）
      Components({
        dts: 'src/components.d.ts',
        resolvers: [NaiveUiResolver()],
      }),
      // 开发期：<base> 用 /ebill/，根路径跳到 /ebill/（与线上子路径部署一致）
      ...devPlugins,
    ],
    resolve: {
      alias: {
        '@': fileURLToPath(new URL('./src', import.meta.url)),
      },
    },
    server: {
      port: 5173,
      proxy: {
        // 开发期把 /ebill/api 透传给后端（后端默认 BASE_PATH=/ebill），避免跨域
        '/ebill/api': {
          target: 'http://localhost:8101',
          changeOrigin: true,
        },
      },
    },
  }
})

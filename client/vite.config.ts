import { fileURLToPath, URL } from 'node:url'
import vue from '@vitejs/plugin-vue'
import { defineConfig } from 'vite'
import Components from 'unplugin-vue-components/vite'
import { NaiveUiResolver } from 'unplugin-vue-components/resolvers'

// https://vite.dev/config/
export default defineConfig({
  // 应用部署在 /eika-bill 子路径下（资源、路由均以该前缀开头）
  base: '/eika-bill/',
  plugins: [
    vue(),
    // Naive UI 组件按需自动引入：模板里用到的 NButton 等无需手动 import，
    // 只在实际使用处打包（naive-ui 是 CSS-in-JS，无样式文件需要引入）
    Components({
      dts: 'src/components.d.ts',
      resolvers: [NaiveUiResolver()],
    }),
    // 开发期访问站点根路径或不带尾斜杠的子路径时跳到 /eika-bill/（与 Express 侧行为一致），免去手敲前缀
    {
      name: 'eika-bill-dev-root-redirect',
      configureServer(server) {
        server.middlewares.use((req, res, next) => {
          if (req.url === '/' || req.url === '/index.html' || req.url === '/eika-bill') {
            res.statusCode = 302
            res.setHeader('Location', '/eika-bill/')
            res.end()
            return
          }
          next()
        })
      },
    },
  ],
  resolve: {
    alias: {
      '@': fileURLToPath(new URL('./src', import.meta.url)),
    },
  },
  server: {
    port: 5173,
    proxy: {
      // 开发期把 /api 透传给后端，避免跨域
      '/api': {
        target: 'http://localhost:3000',
        changeOrigin: true,
      },
    },
  },
})

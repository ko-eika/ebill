import { createApp } from './app.js'
import { dbPath, migrate } from './db.js'

migrate()

const port = Number(process.env.PORT ?? 3000)
const app = createApp()

app.listen(port, () => {
  console.log(`[EikaBill] API: http://localhost:${port}`)
  console.log(`[EikaBill] SQLite: ${dbPath}`)
})

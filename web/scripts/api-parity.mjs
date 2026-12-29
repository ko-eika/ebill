/**
 * EikaBill API 回归测试脚本
 *
 * 用法（在 `web/` 目录下执行）：
 *   1. 准备隔离数据副本：复制 data/ 到临时目录（不要直接对运行库执行）
 *   2. 启动待测服务：PORT=8101 DATA_DIR=/tmp/copy target/release/eikabill-server
 *      （默认 BASE_PATH=/ebill，接口在 /ebill/api 下；若以 BASE_PATH=/ 启动则传 BASE_PATH=/）
 *   3. TEST_DB=/tmp/copy/eika-bill.db BASE=http://127.0.0.1:8101 npm run test:parity
 *
 * 依赖 `web/` 的 devDependencies（better-sqlite3、fflate）：先 `cd web && npm install`。
 */
import fs from 'node:fs'
import crypto from 'node:crypto'
import Database from 'better-sqlite3'
import { zipSync, unzipSync, strFromU8, strToU8 } from 'fflate'

const BASE = process.env.BASE || 'http://127.0.0.1:3300'
// 服务端默认 BASE_PATH=/ebill（接口在 /ebill/api 下）；以 BASE_PATH=/ 启动时传 BASE_PATH=/
const BASE_PATH = (process.env.BASE_PATH ?? '/ebill').replace(/\/+$/, '')
const API = BASE + BASE_PATH + '/api'
const DB_PATH = process.env.TEST_DB || '/tmp/eb-parity/eika-bill.db'
const db = new Database(DB_PATH)
const PASS = 'parity-pass-123'
// 预生成的 Node/Rust 兼容 scrypt 哈希夹具（对应密码 parity-pass-123）
const PASS_HASH = 'scrypt$8jOTL805AU6Jn3nc_Yfl-Q$CNlXMvZeroH8fttk3KOT51LtIXV65fJYYuo030L4T8ocs9kzCf32jFAYN5b5yrgJeUGKc10OKlbbfQKVj1bb1A'
db.prepare("UPDATE users SET password_hash = ? WHERE username = 'eika'").run(PASS_HASH)

let cookie = ''
let csrf = ''
let failures = 0
let passes = 0
function assert(cond, msg, extra = '') {
  if (cond) { passes++; console.log('PASS:', msg) }
  else { failures++; console.log('FAIL:', msg, extra) }
}
function toCents(a) { return Math.round(a * 100) }
const sha = (u8) => crypto.createHash('sha256').update(u8).digest('hex')
async function call(path, opts = {}) {
  const headers = { Connection: 'close', ...(opts.headers || {}) }
  if (cookie) headers.Cookie = cookie
  const method = (opts.method || 'GET').toUpperCase()
  if (csrf && !['GET', 'HEAD', 'OPTIONS'].includes(method)) headers['X-CSRF-Token'] = csrf
  const res = await fetch(API + path, { ...opts, headers })
  const setc = res.headers.get('set-cookie')
  if (setc) cookie = setc.split(';')[0]
  return res
}
async function jcall(path, opts = {}) {
  const res = await call(path, opts)
  const text = await res.text()
  let body
  try { body = JSON.parse(text) } catch { body = { _raw: text.slice(0, 200) } }
  // 登录 / 初始化 / auth/me / change-password 响应会返回与会话绑定的 CSRF token
  if (body && typeof body.csrfToken === 'string') csrf = body.csrfToken
  return { res, body, status: res.status }
}
const jsonReq = (method, body) => ({ method, headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) })

// ===== A. 健康 / 认证 =====
{
  const h = await jcall('/health')
  assert(h.status === 200 && h.body.status === 'ok' && h.body.service === 'eikabill-server' && typeof h.body.sqliteVersion === 'string', 'health ok', JSON.stringify(h.body))
  const st = await jcall('/auth/status')
  assert(st.status === 200 && st.body.initialized === true, 'auth status initialized')
  const bad = await jcall('/auth/login', jsonReq('POST', { username: 'eika', password: 'wrong-password' }))
  assert(bad.status === 401 && bad.body.error?.code === 'INVALID_CREDENTIALS', 'login wrong password 401')
  const login = await jcall('/auth/login', jsonReq('POST', { username: 'eika', password: PASS }))
  assert(login.status === 200 && login.body.user?.username === 'eika' && login.body.user?.role === 'admin' && cookie.startsWith('eikabill_session='), 'login eika 200 + cookie')
  assert(typeof login.body.user?.createdAt === 'string' && login.body.user.createdAt.endsWith('Z'), 'user createdAt ISO format')
  const me = await jcall('/auth/me')
  assert(me.status === 200 && me.body.user?.id === login.body.user.id, 'auth me')
  const origName = me.body.user.displayName
  const patch = await jcall('/auth/me', jsonReq('PATCH', { displayName: '管理员R' }))
  assert(patch.status === 200 && patch.body.user?.displayName === '管理员R', 'patch me displayName')
  await jcall('/auth/me', jsonReq('PATCH', { displayName: origName }))
  const badCur = await jcall('/auth/change-password', jsonReq('POST', { currentPassword: 'nope', newPassword: 'newpass-123' }))
  assert(badCur.status === 400 && badCur.body.error?.code === 'INVALID_CURRENT_PASSWORD', 'change password wrong current')
  const chg = await jcall('/auth/change-password', jsonReq('POST', { currentPassword: PASS, newPassword: 'parity-pass-456' }))
  assert(chg.status === 200 && chg.body.ok === true, 'change password ok')
  const oldLogin = await jcall('/auth/login', jsonReq('POST', { username: 'eika', password: PASS }))
  assert(oldLogin.status === 401, 'old password rejected')
  const newLogin = await jcall('/auth/login', jsonReq('POST', { username: 'eika', password: 'parity-pass-456' }))
  assert(newLogin.status === 200, 'new password login ok')
  const logout = await jcall('/auth/logout', { method: 'POST' })
  assert(logout.status === 200 && logout.body.ok === true, 'logout ok')
  const afterLogout = await jcall('/auth/me')
  assert(afterLogout.status === 401 && afterLogout.body.error?.code === 'UNAUTHENTICATED', 'me after logout 401')
  // 重新登录
  const relogin = await jcall('/auth/login', jsonReq('POST', { username: 'eika', password: 'parity-pass-456' }))
  assert(relogin.status === 200, 'relogin ok')
}
// 通过改过的密码测试顺便把密码还原为 PASS 以便后续
{
  const chg = await jcall('/auth/change-password', jsonReq('POST', { currentPassword: 'parity-pass-456', newPassword: PASS }))
  assert(chg.status === 200, 'restore password ok')
}

// ===== B. 用户管理 =====
const adminCookie = cookie
const adminCsrf = csrf
let createdUserId = ''
{
  const d = await jcall('/users/directory')
  assert(d.status === 200 && Array.isArray(d.body.users) && d.body.users.some((u) => u.username === 'eika'), 'users directory')
  const cu = await jcall('/users', jsonReq('POST', { username: 'parityuser', displayName: '测试员', password: 'userpass-123', role: 'user' }))
  assert(cu.status === 201 && cu.body.user?.username === 'parityuser' && cu.body.user?.isActive === true, 'create user 201')
  createdUserId = cu.body.user.id
  const dup = await jcall('/users', jsonReq('POST', { username: 'parityuser', password: 'userpass-123' }))
  assert(dup.status === 409 && dup.body.error?.code === 'USERNAME_TAKEN', 'duplicate username 409')
  const bad = await jcall('/users', jsonReq('POST', { username: 'a', password: 'short' }))
  assert(bad.status === 400 && bad.body.error?.code === 'INVALID_INPUT' && Array.isArray(bad.body.error?.details), 'user validation 400 with details')
  const lu = await jcall('/users')
  assert(lu.status === 200 && lu.body.users.some((u) => u.id === createdUserId), 'list users')
  const selfDemote = await jcall(`/users/${cu.body.user.id}`, jsonReq('PATCH', { role: 'admin' }))
  assert(selfDemote.status === 200 && selfDemote.body.user.role === 'admin', 'promote user ok')
  const selfDis = await jcall(`/users/${(await jcall('/auth/me')).body.user.id}`, jsonReq('PATCH', { isActive: false }))
  assert(selfDis.status === 400 && selfDis.body.error?.code === 'CANNOT_DISABLE_SELF', 'cannot disable self')
  const selfDemoteAdmin = await jcall(`/users/${(await jcall('/auth/me')).body.user.id}`, jsonReq('PATCH', { role: 'user' }))
  assert(selfDemoteAdmin.status === 400 && selfDemoteAdmin.body.error?.code === 'CANNOT_DEMOTE_SELF', 'cannot demote self')
  const selfDel = await jcall(`/users/${(await jcall('/auth/me')).body.user.id}`, { method: 'DELETE' })
  assert(selfDel.status === 400 && selfDel.body.error?.code === 'CANNOT_DELETE_SELF', 'cannot delete self')
  const disable = await jcall(`/users/${createdUserId}`, jsonReq('PATCH', { isActive: false }))
  assert(disable.status === 200 && disable.body.user.isActive === false, 'disable user')
  const disLogin = await jcall('/auth/login', jsonReq('POST', { username: 'parityuser', password: 'userpass-123' }))
  assert(disLogin.status === 403 && disLogin.body.error?.code === 'ACCOUNT_DISABLED', 'disabled login 403')
  await jcall(`/users/${createdUserId}`, jsonReq('PATCH', { isActive: true, role: 'user' }))
  const reset = await jcall(`/users/${createdUserId}/reset-password`, jsonReq('POST', { password: 'newuserpass-123' }))
  assert(reset.status === 200 && reset.body.ok === true, 'admin reset password')
  // 普通用户权限边界
  const nl = await jcall('/auth/login', jsonReq('POST', { username: 'parityuser', password: 'newuserpass-123' }))
  assert(nl.status === 200 && nl.body.user.role === 'user', 'normal user login')
  const forbiddenUsers = await jcall('/users')
  assert(forbiddenUsers.status === 403 && forbiddenUsers.body.error?.code === 'FORBIDDEN', 'normal user list users 403')
  const dir2 = await jcall('/users/directory')
  assert(dir2.status === 200, 'normal user directory ok')
  cookie = adminCookie
  csrf = adminCsrf
}

// ===== C. 账本 / 成员 / 分类 =====
let tempLedgerId = ''
let eikaUserId = ''
let parityUserId = createdUserId
let memberA = ''
let memberB = ''
let parentCat = ''
let childCat = ''
{
  const list = await jcall('/ledgers')
  assert(list.status === 200 && list.body.ledgers.length >= 2, 'list ledgers')
  const home = list.body.ledgers.find((l) => l.name.startsWith('宅基地自建房'))
  const testL = list.body.ledgers.find((l) => l.name === '测试账本')
  const homeBills = home ? home.bills.length : 0
  const homeTotal = home ? home.bills.reduce((s, b) => s + toCents(b.amount), 0) : 0
  assert(!!home && homeBills === 46 && homeTotal === 9318650, `home ledger ${homeBills} bills / ${homeTotal}`)
  assert(!!testL && testL.bills.length === 23, 'test ledger 23 bills')
  const meBody = (await jcall('/auth/me')).body
  eikaUserId = meBody.user.id

  const cr = await jcall('/ledgers', jsonReq('POST', { name: '接口测试账本', description: '测试', color: '#2563eb' }))
  assert(cr.status === 201 && cr.body.ledger?.name === '接口测试账本' && cr.body.ledger.members.length === 1 && cr.body.ledger.categories.length === 4, 'create ledger with default 4 categories')
  tempLedgerId = cr.body.ledger.id
  const upd = await jcall(`/ledgers/${tempLedgerId}`, jsonReq('PATCH', { name: '接口测试账本2', description: '更新说明' }))
  assert(upd.status === 200 && upd.body.ledger.name === '接口测试账本2' && upd.body.ledger.color === '#2563eb', 'update ledger keeps color')

  // 非成员读取应 404
  const savedCookie = cookie
  const savedCsrf = csrf
  const nl = await jcall('/auth/login', jsonReq('POST', { username: 'parityuser', password: 'newuserpass-123' }))
  const nonMemberPatch = await jcall(`/ledgers/${tempLedgerId}`, jsonReq('PATCH', { name: 'hack' }))
  assert(nonMemberPatch.status === 404 && nonMemberPatch.body.error?.code === 'LEDGER_NOT_FOUND', 'non-member ledger access 404')
  cookie = savedCookie
  csrf = savedCsrf
  assert(nl.status === 200, 'login normal user for boundary test')

  // 成员
  const am = await jcall(`/ledgers/${tempLedgerId}/members`, jsonReq('POST', { name: '临时成员A', permission: 'read' }))
  assert(am.status === 201 && am.body.ledger.members.length === 2, 'add unbound member')
  memberA = am.body.ledger.members.find((m) => m.name === '临时成员A').id
  assert(am.body.ledger.members.find((m) => m.name === '临时成员A').permission === 'write', 'unbound member permission normalized write')
  const bm = await jcall(`/ledgers/${tempLedgerId}/members`, jsonReq('POST', { userId: parityUserId, permission: 'read' }))
  assert(bm.status === 201 && bm.body.ledger.members.some((m) => m.userId === parityUserId && m.permission === 'read' && m.name === '测试员'), 'bind user member name from displayName')
  memberB = bm.body.ledger.members.find((m) => m.userId === parityUserId).id
  const bm2 = await jcall(`/ledgers/${tempLedgerId}/members`, jsonReq('POST', { name: '重复', userId: parityUserId }))
  assert(bm2.status === 409 && bm2.body.error?.code === 'USER_ALREADY_MEMBER', 'bind duplicate user 409')
  const pm = await jcall(`/ledgers/${tempLedgerId}/members/${memberA}`, jsonReq('PATCH', { name: '成员A改名', permission: 'write' }))
  assert(pm.status === 200 && pm.body.ledger.members.some((m) => m.id === memberA && m.name === '成员A改名'), 'update member name')
  const emptyName = await jcall(`/ledgers/${tempLedgerId}/members`, jsonReq('POST', { name: '' }))
  assert(emptyName.status === 400 && emptyName.body.error?.code === 'INVALID_INPUT' && emptyName.body.error?.message === '请输入成员名称', 'empty member name 400')

  // 分类
  const pc = await jcall(`/ledgers/${tempLedgerId}/categories`, jsonReq('POST', { name: '父分类', color: '#f97316', icon: 'food' }))
  assert(pc.status === 201, 'add parent category')
  parentCat = pc.body.ledger.categories.find((c) => c.name === '父分类').id
  const cc = await jcall(`/ledgers/${tempLedgerId}/categories`, jsonReq('POST', { name: '子分类', color: '#3b82f6', parentId: parentCat }))
  assert(cc.status === 201 && cc.body.ledger.categories.find((c) => c.name === '子分类').parentId === parentCat, 'add child category')
  childCat = cc.body.ledger.categories.find((c) => c.name === '子分类').id
  const dupCat = await jcall(`/ledgers/${tempLedgerId}/categories`, jsonReq('POST', { name: '父分类', color: '#fff', parentId: null }))
  assert(dupCat.status === 400 && dupCat.body.error?.code === 'CATEGORY_NAME_EXISTS', 'duplicate sibling category 400')
  const cycle = await jcall(`/ledgers/${tempLedgerId}/categories/${parentCat}`, jsonReq('PATCH', { name: '父分类', color: '#f97316', parentId: childCat }))
  assert(cycle.status === 400 && cycle.body.error?.code === 'CATEGORY_CYCLE', 'category cycle rejected')
  const delParent = await jcall(`/ledgers/${tempLedgerId}/categories/${parentCat}`, { method: 'DELETE' })
  assert(delParent.status === 400 && delParent.body.error?.code === 'CATEGORY_IN_USE', 'delete category with child rejected')
  const updChild = await jcall(`/ledgers/${tempLedgerId}/categories/${childCat}`, jsonReq('PATCH', { name: '子分类2', color: '#059669', parentId: parentCat }))
  assert(updChild.status === 200 && updChild.body.ledger.categories.find((c) => c.id === childCat).name === '子分类2', 'update child category')
}

// ===== D. 附件 / 上传 / 账目 / 结算 =====
let uploadedId = ''
let uploadedId2 = ''
let folderId = ''
{
  const ledgers1 = (await jcall('/ledgers')).body.ledgers
  const tempL = ledgers1.find((l) => l.id === tempLedgerId)
  const ownerMemberId = tempL.members.find((m) => m.role === 'owner').id
  const data1 = Buffer.from('hello eika bill').toString('base64')
  const u1 = await jcall(`/ledgers/${tempLedgerId}/attachments`, jsonReq('POST', { name: 'hello.txt', type: 'text/plain', data: `data:text/plain;base64,${data1}` }))
  assert(u1.status === 201 && u1.body.attachment?.name === 'hello.txt' && u1.body.duplicate === false && u1.body.attachment.usageCount === 0, 'upload ledger attachment 201')
  uploadedId = u1.body.attachment.id
  const u1dup = await jcall(`/ledgers/${tempLedgerId}/attachments`, jsonReq('POST', { name: 'hello2.txt', type: 'text/plain', data: data1 }))
  assert(u1dup.status === 200 && u1dup.body.duplicate === true && u1dup.body.attachment.id === uploadedId, 'duplicate attachment dedupe by sha256')
  const f1 = await jcall(`/ledgers/${tempLedgerId}/attachment-folders`, jsonReq('POST', { name: '凭证夹' }))
  assert(f1.status === 201 && f1.body.folder?.name === '凭证夹', 'create attachment folder')
  folderId = f1.body.folder.id
  const fdup = await jcall(`/ledgers/${tempLedgerId}/attachment-folders`, jsonReq('POST', { name: '凭证夹' }))
  assert(fdup.status === 400 && fdup.body.error?.code === 'FOLDER_NAME_EXISTS', 'duplicate folder 400')
  const data2 = Buffer.from('second file content').toString('base64')
  const u2 = await jcall(`/ledgers/${tempLedgerId}/attachments`, jsonReq('POST', { name: 'second.txt', type: 'text/plain', data: data2, folderId }))
  assert(u2.status === 201 && u2.body.attachment.folderId === folderId, 'upload attachment into folder')
  uploadedId2 = u2.body.attachment.id
  const renFold = await jcall(`/ledgers/${tempLedgerId}/attachment-folders/${folderId}`, jsonReq('PATCH', { name: '凭证夹2' }))
  assert(renFold.status === 200 && renFold.body.folder.name === '凭证夹2', 'rename folder')
  const updAtt = await jcall(`/ledgers/${tempLedgerId}/attachments/${uploadedId}`, jsonReq('PATCH', { name: 'hello-renamed.txt', folderId: null }))
  assert(updAtt.status === 200 && updAtt.body.attachment.name === 'hello-renamed.txt', 'rename attachment')
  const listAtt = await jcall(`/ledgers/${tempLedgerId}/attachments`)
  assert(listAtt.status === 200 && listAtt.body.folders.length === 1 && listAtt.body.attachments.length === 2 && listAtt.body.attachments.every((a) => a.usageCount === 0), 'list attachments/folders')

  // 旧版上传 + 下载
  const leg = await jcall('/uploads', jsonReq('POST', { name: 'legacy.txt', type: 'text/plain', data: data1 }))
  assert(leg.status === 201 && leg.body.attachment?.url?.startsWith(`${BASE_PATH}/api/uploads/`), 'legacy upload 201')
  const getLeg = await call(`/uploads/${leg.body.attachment.id}`)
  const buf = Buffer.from(await getLeg.arrayBuffer())
  assert(getLeg.status === 200 && buf.toString() === 'hello eika bill' && getLeg.headers.get('content-type') === 'text/plain', 'get upload streams content + headers')
  const getLeg404 = await call('/uploads/does-not-exist')
  assert(getLeg404.status === 404, 'get missing upload 404')

  // 账目
  const billBody = (amount, over = {}) => ({
    title: '测试账目', amount, date: '2026-12-28',
    paymentDetails: [{ categoryId: childCat, memberId: ownerMemberId, amount, paidAt: '2026-12-28 10:00' }],
    bearerDetails: [{ memberId: ownerMemberId, amount }],
    note: ' 备注内容 ', attachments: [{ id: uploadedId }], ...over,
  })
  const b1 = await jcall(`/ledgers/${tempLedgerId}/bills`, jsonReq('POST', billBody(12.34)))
  assert(b1.status === 201 && b1.body.ledger.bills.length === 1, 'create bill 201')
  const createdBill = b1.body.ledger.bills[0]
  assert(createdBill.amount === 12.34 && createdBill.note === '备注内容' && createdBill.attachments.length === 1 && createdBill.attachments[0].id === uploadedId, 'bill fields + attachment resolved')
  const badTotal = await jcall(`/ledgers/${tempLedgerId}/bills`, jsonReq('POST', billBody(12.34, { bearerDetails: [{ memberId: ownerMemberId, amount: 5 }] })))
  assert(badTotal.status === 400 && badTotal.body.error?.message === '承担明细金额合计需等于账目金额', 'bill bearer total mismatch 400')
  const badPay = await jcall(`/ledgers/${tempLedgerId}/bills`, jsonReq('POST', billBody(12.34, { paymentDetails: [{ categoryId: childCat, memberId: ownerMemberId, amount: 12.34, paidAt: null }] })))
  assert(badPay.status === 400 && badPay.body.error?.message === '请填写付款日期', 'bill missing paidAt 400')
  const dupBearer = await jcall(`/ledgers/${tempLedgerId}/bills`, jsonReq('POST', billBody(12.34, { bearerDetails: [{ memberId: ownerMemberId, amount: 5 }, { memberId: ownerMemberId, amount: 7.34 }] })))
  assert(dupBearer.status === 400 && dupBearer.body.error?.message === '承担人不能重复', 'bill duplicate bearer 400')
  const patchBill = await jcall(`/ledgers/${tempLedgerId}/bills/${createdBill.id}`, jsonReq('PATCH', billBody(20, { title: '测试账目改', paymentDetails: [{ categoryId: childCat, memberId: ownerMemberId, amount: 20, paidAt: '2026-12-28 11:00' }], bearerDetails: [{ memberId: ownerMemberId, amount: 20 }] })))
  assert(patchBill.status === 200 && patchBill.body.ledger.bills[0].amount === 20 && patchBill.body.ledger.bills[0].title === '测试账目改', 'update bill')

  // 结算
  const sBody = (from, to, over = {}) => ({ fromMemberId: from, toMemberId: to, amount: 5, date: '2026-12-28', note: ' 转账备注 ', attachments: [{ id: uploadedId2 }], ...over })
  const s1 = await jcall(`/ledgers/${tempLedgerId}/settlements`, jsonReq('POST', sBody(ownerMemberId, memberA)))
  assert(s1.status === 201 && s1.body.ledger.settlements.length === 1 && s1.body.ledger.settlements[0].note === '转账备注', 'create settlement 201')
  const sid = s1.body.ledger.settlements[0].id
  const sSame = await jcall(`/ledgers/${tempLedgerId}/settlements`, jsonReq('POST', sBody(ownerMemberId, ownerMemberId)))
  assert(sSame.status === 400 && sSame.body.error?.code === 'INVALID_SETTLEMENT', 'settlement same member rejected')
  const sPatch = await jcall(`/ledgers/${tempLedgerId}/settlements/${sid}`, jsonReq('PATCH', sBody(ownerMemberId, memberA, { amount: 6 })))
  assert(sPatch.status === 200 && sPatch.body.ledger.settlements[0].amount === 6, 'update settlement')
  const sDel = await jcall(`/ledgers/${tempLedgerId}/settlements/${sid}`, { method: 'DELETE' })
  assert(sDel.status === 200 && sDel.body.ledger.settlements.length === 0, 'delete settlement')

  // 删除附件（被引用时剥离引用，无引用时清理 uploads/磁盘）
  const u3 = await jcall(`/ledgers/${tempLedgerId}/attachments`, jsonReq('POST', { name: 'delete-me.txt', type: 'text/plain', data: Buffer.from('to delete').toString('base64') }))
  const delAtt = await jcall(`/ledgers/${tempLedgerId}/attachments/${u3.body.attachment.id}`, { method: 'DELETE' })
  assert(delAtt.status === 200 && delAtt.body.ok === true, 'delete unreferenced attachment')
  const getDel = await call(`/uploads/${u3.body.attachment.id}`)
  assert(getDel.status === 404, 'deleted attachment upload removed')
  const listAfter = await jcall(`/ledgers/${tempLedgerId}/attachments`)
  assert(listAfter.body.attachments.find((a) => a.id === uploadedId)?.usageCount === 1, 'usageCount reflects bill reference')
  const delFolder = await jcall(`/ledgers/${tempLedgerId}/attachment-folders/${folderId}`, { method: 'DELETE' })
  assert(delFolder.status === 200, 'delete folder (attachment folderId set null)')
  // 删除账单
  const delBill = await jcall(`/ledgers/${tempLedgerId}/bills/${createdBill.id}`, { method: 'DELETE' })
  assert(delBill.status === 200 && delBill.body.ledger.bills.length === 0, 'delete bill')
}

// ===== E. .ebill 导出 / 差异计划 / 导入 =====
const extraLedgerIds = []
{
  const list = (await jcall('/ledgers')).body.ledgers
  const home = list.find((l) => l.name.startsWith('宅基地自建房'))
  const homeBills = home ? home.bills.length : 0
  const homeTotal = home ? home.bills.reduce((s, b) => s + toCents(b.amount), 0) : 0
  const homeCategories = home ? home.categories.length : 0
  const exp = await call(`/ledgers/${home.id}/export`)
  const expBuf = Buffer.from(await exp.arrayBuffer())
  fs.writeFileSync('/tmp/parity-export.ebill', expBuf)
  assert(exp.status === 200 && expBuf.length > 1000000 && (exp.headers.get('content-type') || '').includes('application/octet-stream'), 'export ebill 200')
  assert((exp.headers.get('content-disposition') || '').includes('.ebill') && exp.headers.get('content-disposition').includes('filename*=UTF-8'), 'export content-disposition')
  const entries = unzipSync(new Uint8Array(expBuf))
  const manifest = JSON.parse(strFromU8(entries['manifest.json']))
  const data = JSON.parse(strFromU8(entries['ledger.json']))
  assert(manifest.format === 'eikabill-ledger' && manifest.formatVersion === 1 && manifest.idAlgorithm === 'snowflake-2020', 'ebill manifest metadata')
  assert(manifest.ledgerSha256 === sha(entries['ledger.json']), 'ebill ledger sha256')
  assert(manifest.files.length === 68 && manifest.files.every((f) => entries[f.path] && entries[f.path].length === f.size && sha(entries[f.path]) === f.sha256), 'ebill 68 attachment checksums')
  assert(data.bills.length === homeBills && data.bills.reduce((s, b) => s + toCents(b.amount), 0) === homeTotal && data.members.length === 3, 'ebill ledger data counts')

  // 构造修改包：改备注 + 新增 + 删除
  const modEntries = {}
  for (const k of Object.keys(entries)) if (k !== 'ledger.json' && k !== 'manifest.json') modEntries[k] = new Uint8Array(entries[k])
  const modLedger = JSON.parse(strFromU8(entries['ledger.json']))
  modLedger.bills[1].note = '【导入方修改】备注已更新'
  const nb = JSON.parse(JSON.stringify(modLedger.bills[0]))
  nb.id = '999000000000000001'; nb.title = '新增测试账目'; nb.amount = 123.45; nb.date = '2026-12-24'; nb.note = '导入新增'
  nb.paymentDetails = [{ ...nb.paymentDetails[0], id: '999000000000000010', amount: 123.45 }]
  nb.bearerDetails = [{ ...nb.bearerDetails[0], amount: 123.45 }]
  nb.attachments = []
  modLedger.bills.push(nb)
  const removedBill = modLedger.bills[modLedger.bills.length - 2]
  modLedger.bills.splice(modLedger.bills.length - 2, 1)
  const modBytes = strToU8(JSON.stringify(modLedger, null, 2))
  const modManifest = { ...manifest, ledgerSha256: sha(modBytes) }
  modEntries['ledger.json'] = modBytes
  modEntries['manifest.json'] = strToU8(JSON.stringify(modManifest, null, 2))
  const modBuf = Buffer.from(zipSync(modEntries))
  fs.writeFileSync('/tmp/parity-modified.ebill', modBuf)
  const badBuf = Buffer.from(zipSync({ ...modEntries, 'ledger.json': strToU8(strFromU8(modEntries['ledger.json']).replace('导入方修改', '篡改')) }))
  const hua = data.members.find((m) => m.name === '华').id
  const uploadRaw = (path, buf, headers = {}) => call(path, { method: 'POST', headers: { 'Content-Type': 'application/octet-stream', ...headers }, body: buf })
  const encDec = (d) => Buffer.from(JSON.stringify(d)).toString('base64')
  const expectedBase = homeTotal - toCents(removedBill.amount)

  // plan merge on home
  let pr = await uploadRaw(`/ledgers/import/plan?mode=merge&targetLedgerId=${home.id}&bindMemberId=${hua}`, modBuf)
  let pj = JSON.parse(await pr.text())
  let plan = pj.plan
  assert(pr.status === 200 && plan.totals.before.bills === homeBills && plan.totals.after.bills === homeBills + 1 && plan.totals.after.totalAmountCents === homeTotal + 12345, `plan merge totals ${homeBills}->${homeBills + 1} / ${homeTotal + 12345}`)
  const conflictBills = plan.sections.bills.filter((i) => i.status === 'conflict')
  const addedRow = plan.sections.bills.find((i) => i.status === 'added')
  const existingOnly = plan.sections.bills.find((i) => i.existing && !i.incoming)
  assert(conflictBills.length === 1 && conflictBills[0].diffFields.includes('note') && conflictBills[0].diffFields.length === 1, 'plan conflict only on note')
  assert(!!addedRow && !!existingOnly && plan.sections.bills.length === homeBills + 1, 'plan added + existing-only rows')
  assert(plan.sections.attachments.every((i) => i.decision === 'keep' && i.status === 'unchanged'), 'plan attachments matched by sha keep')

  // decisions
  const decisions = { bills: { [addedRow.key]: 'keep', [existingOnly.key]: 'drop' } }
  pr = await uploadRaw(`/ledgers/import/plan?mode=merge&targetLedgerId=${home.id}&bindMemberId=${hua}`, modBuf, { 'X-Ebill-Decisions': encDec(decisions) })
  pj = JSON.parse(await pr.text())
  assert(pj.plan.totals.after.bills === homeBills - 1 && pj.plan.totals.after.totalAmountCents === expectedBase, `plan with decisions ${homeBills - 1} / ${expectedBase}`)

  // 损坏文件 / 非 zip / 非法绑定 / 非法决策
  let r = await uploadRaw(`/ledgers/import/plan?mode=new&bindMemberId=${hua}`, badBuf)
  let eb = JSON.parse(await r.text())
  assert(r.status === 400 && eb.error?.code === 'EBILL_CHECKSUM_MISMATCH', 'corrupt ebill checksum rejected')
  r = await uploadRaw(`/ledgers/import/plan?mode=new&bindMemberId=${hua}`, Buffer.from('not a zip'))
  eb = JSON.parse(await r.text())
  assert(r.status === 400 && eb.error?.code === 'INVALID_EBILL', 'non-zip rejected')
  r = await uploadRaw('/ledgers/import?mode=new&bindMemberId=NOPE', modBuf)
  eb = JSON.parse(await r.text())
  assert(r.status === 400 && eb.error?.code === 'INVALID_BIND_MEMBER', 'invalid bind member rejected')
  const catIdx = modLedger.categories.findIndex((c) => c.id === modLedger.bills[0].paymentDetails[0].categoryId)
  r = await uploadRaw(`/ledgers/import?mode=new&bindMemberId=${hua}`, modBuf, { 'X-Ebill-Decisions': encDec({ categories: { [`incoming:${catIdx}`]: 'drop' } }) })
  eb = JSON.parse(await r.text())
  assert(r.status === 400 && eb.error?.code === 'INVALID_DECISION', 'drop referenced category rejected')

  // 导入：新账本（跳过新增）
  r = await uploadRaw(`/ledgers/import?mode=new&bindMemberId=${hua}`, modBuf, { 'X-Ebill-Decisions': encDec(decisions) })
  let imp = JSON.parse(await r.text())
  assert(r.status === 200 && imp.ledger?.bills?.length === homeBills - 1 && imp.ledger.bills.reduce((s, b) => s + toCents(b.amount), 0) === expectedBase, `import new with decisions ${homeBills - 1} bills / ${expectedBase}`)
  const newL = imp.ledger
  extraLedgerIds.push(newL.id)
  assert(newL.members.find((m) => m.name === '华').userId === eikaUserId && newL.members.find((m) => m.name === '华').role === 'owner' && newL.members.filter((m) => m.name !== '华').every((m) => !m.userId), 'new ledger owner bound to hua only')

  // 导入：合并到新临时账本
  const cr = await jcall('/ledgers', jsonReq('POST', { name: '合并测试账本', description: '', color: '#2563eb' }))
  const mergeLedger = cr.body.ledger
  extraLedgerIds.push(mergeLedger.id)
  r = await uploadRaw(`/ledgers/import?mode=merge&targetLedgerId=${mergeLedger.id}&bindMemberId=${hua}`, modBuf)
  imp = JSON.parse(await r.text())
  assert(r.status === 200 && imp.ledger?.bills?.length === homeBills && imp.ledger.bills.reduce((s, b) => s + toCents(b.amount), 0) === homeTotal - toCents(removedBill.amount) + 12345, `import merge into temp ${homeBills} bills / ${homeTotal - toCents(removedBill.amount) + 12345}`)
  assert(imp.ledger.members.some((m) => m.userId === eikaUserId && m.role === 'owner'), 'merge keeps existing owner')

  // 导入：覆盖默认（原有内容 + 新文件）
  const cr2 = await jcall('/ledgers', jsonReq('POST', { name: '覆盖测试账本', description: '', color: '#2563eb' }))
  const repLedger = cr2.body.ledger
  extraLedgerIds.push(repLedger.id)
  r = await uploadRaw(`/ledgers/import?mode=merge&targetLedgerId=${repLedger.id}&bindMemberId=${hua}`, expBuf)
  assert(r.status === 200, 'seed replace ledger with original export')
  pr = await uploadRaw(`/ledgers/import/plan?mode=replace&targetLedgerId=${repLedger.id}&bindMemberId=${hua}`, modBuf)
  pj = JSON.parse(await pr.text())
  assert(pj.plan.totals.after.bills === homeBills && pj.plan.totals.after.totalAmountCents === homeTotal - toCents(removedBill.amount) + 12345, `replace default plan ${homeBills} bills / ${homeTotal - toCents(removedBill.amount) + 12345}`)
  assert(pj.plan.sections.bills.filter((i) => i.decision === 'drop').length === 1, 'replace default drops 1 existing-only bill')
  r = await uploadRaw(`/ledgers/import?mode=replace&targetLedgerId=${repLedger.id}&bindMemberId=${hua}`, modBuf)
  imp = JSON.parse(await r.text())
  assert(r.status === 200 && imp.ledger?.id === repLedger.id, 'replace keeps ledger id')
  const repL = imp.ledger
  assert(repL.bills.length === homeBills && repL.bills.reduce((s, b) => s + toCents(b.amount), 0) === homeTotal - toCents(removedBill.amount) + 12345, 'replace default bills/total')
  assert(repL.members.length === 3 && repL.members.find((m) => m.name === '华').role === 'owner' && repL.members.filter((m) => m.name !== '华').every((m) => !m.userId), 'replace members owner hua bound')
  assert(repL.categories.length === homeCategories && repL.name === home.name, `replace categories ${homeCategories} + ledger name`)

  // 非所有者覆盖/计划被拒绝
  const saved = cookie
  const savedCsrf = csrf
  // 使用普通用户创建账本，再切回管理员尝试覆盖
  const nl = await jcall('/auth/login', jsonReq('POST', { username: 'parityuser', password: 'newuserpass-123' }))
  const cOther = await jcall('/ledgers', jsonReq('POST', { name: '他人账本', description: '', color: '#2563eb' }))
  const otherId = cOther.body.ledger.id
  cookie = saved
  csrf = savedCsrf
  r = await uploadRaw(`/ledgers/import?mode=replace&targetLedgerId=${otherId}&bindMemberId=${hua}`, modBuf)
  eb = JSON.parse(await r.text())
  assert(r.status === 400 && eb.error?.code === 'FORBIDDEN', 'replace other ledger forbidden 400')
  r = await uploadRaw(`/ledgers/import/plan?mode=merge&targetLedgerId=${otherId}&bindMemberId=${hua}`, modBuf)
  eb = JSON.parse(await r.text())
  assert(r.status === 400 && eb.error?.code === 'FORBIDDEN', 'plan other ledger forbidden 400')

  // 他人账本由所有者自行删除（管理员不再拥有删除他人账本的权限）
  const nl2 = await jcall('/auth/login', jsonReq('POST', { username: 'parityuser', password: 'newuserpass-123' }))
  assert(nl2.status === 200, 'relogin owner for cleanup')
  const delOther = await jcall(`/ledgers/${otherId}`, { method: 'DELETE' })
  assert(delOther.status === 200, 'cleanup delete other ledger as owner')
  cookie = saved
  csrf = savedCsrf

  // 清理
  for (const id of [tempLedgerId, ...extraLedgerIds]) {
    const del = await jcall(`/ledgers/${id}`, { method: 'DELETE' })
    if (del.status !== 200) console.log('cleanup ledger failed', id, del.status)
  }
  const delUser = await jcall(`/users/${createdUserId}`, { method: 'DELETE' })
  assert(delUser.status === 200, 'cleanup delete parity user')
  const left = await jcall('/ledgers')
  assert(left.body.ledgers.length === 2, 'ledgers back to 2 after cleanup')
  const fk = db.prepare('PRAGMA foreign_key_check').all()
  assert(fk.length === 0, 'foreign_key_check clean')
}

console.log(`RESULT passes=${passes} failures=${failures}`)
if (failures > 0) process.exit(1)

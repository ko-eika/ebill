/** 图片选择与压缩：用于 AI 助手识别小票 / 截图 */

const MAX_DIMENSION = 1600
/** dataURL 字符预算，后端限制约 8MB，这里留出安全余量 */
const MAX_DATA_URL_CHARS = 6_500_000

const ALLOWED_TYPES = [
  'image/png',
  'image/jpeg',
  'image/jpg',
  'image/webp',
  'image/gif',
]

export interface PickedImage {
  dataUrl: string
  name: string
}

function readAsDataURL(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => resolve(String(reader.result))
    reader.onerror = () => reject(reader.error ?? new Error('read failed'))
    reader.readAsDataURL(blob)
  })
}

function loadImage(dataUrl: string): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const image = new Image()
    image.onload = () => resolve(image)
    image.onerror = () => reject(new Error('image decode failed'))
    image.src = dataUrl
  })
}

/**
 * 读取图片并压缩为不超过约束的 dataURL。
 * 小图保持原样；大图按最长边 1600px 缩放并迭代降低 JPEG 质量。
 */
export async function compressImageFile(file: File): Promise<PickedImage> {
  if (!ALLOWED_TYPES.includes(file.type)) {
    throw new Error('UNSUPPORTED_IMAGE')
  }
  const original = await readAsDataURL(file)
  if (original.length <= MAX_DATA_URL_CHARS && file.size <= 1_500_000) {
    try {
      const image = await loadImage(original)
      if (
        image.naturalWidth <= MAX_DIMENSION &&
        image.naturalHeight <= MAX_DIMENSION
      ) {
        return { dataUrl: original, name: file.name }
      }
    } catch {
      // 解码失败则继续走 canvas 重编码，仍失败再抛错
    }
  }

  const image = await loadImage(original)
  if (!image.naturalWidth || !image.naturalHeight) {
    throw new Error('UNSUPPORTED_IMAGE')
  }
  const scale = Math.min(
    1,
    MAX_DIMENSION / image.naturalWidth,
    MAX_DIMENSION / image.naturalHeight,
  )
  const width = Math.max(1, Math.round(image.naturalWidth * scale))
  const height = Math.max(1, Math.round(image.naturalHeight * scale))
  const canvas = document.createElement('canvas')
  canvas.width = width
  canvas.height = height
  const context = canvas.getContext('2d')
  if (!context) throw new Error('UNSUPPORTED_IMAGE')
  context.fillStyle = '#ffffff'
  context.fillRect(0, 0, width, height)
  context.drawImage(image, 0, 0, width, height)

  for (const quality of [0.86, 0.72, 0.6, 0.48]) {
    const dataUrl = canvas.toDataURL('image/jpeg', quality)
    if (dataUrl.length <= MAX_DATA_URL_CHARS) {
      return { dataUrl, name: file.name }
    }
  }
  throw new Error('IMAGE_TOO_LARGE')
}

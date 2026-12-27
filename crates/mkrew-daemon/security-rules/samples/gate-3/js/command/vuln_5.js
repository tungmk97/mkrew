import { spawn } from 'node:child_process';
import { once } from 'node:events';

const MEDIA_ROOT = '/var/media';

function buildThumbnailScript({ source, width }) {
  return `convert ${MEDIA_ROOT}/${source} -resize ${width} ${MEDIA_ROOT}/thumbs/out.png`;
}

export async function POST(request) {
  const form = await request.formData();
  const job = {
    source: form.get('source'),
    width: Number.parseInt(form.get('width'), 10) || 200,
  };
  const child = spawn('sh', ['-c', buildThumbnailScript(job)]);
  const [code] = await once(child, 'close');
  return Response.json({ ok: code === 0 });
}

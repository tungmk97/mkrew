'use server';

export async function registerWebhook(formData) {
  const target = new URL(String(formData.get('callback')));
  if (target.protocol !== 'https:' && target.protocol !== 'http:') {
    throw new Error('Unsupported protocol');
  }
  const response = await fetch(target, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ event: 'ping' }),
  });
  return { delivered: response.ok, status: response.status };
}

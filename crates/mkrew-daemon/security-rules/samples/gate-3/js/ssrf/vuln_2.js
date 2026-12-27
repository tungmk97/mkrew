'use server';

export async function sendTestEvent(formData) {
  const endpoint = String(formData.get('endpoint'));
  if (!endpoint.startsWith('https://') && !endpoint.startsWith('http://')) {
    return { error: 'Endpoint must be a web address' };
  }

  const response = await fetch(endpoint, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ type: 'ping', sentAt: Date.now() }),
  });

  return { status: response.status, body: await response.text() };
}

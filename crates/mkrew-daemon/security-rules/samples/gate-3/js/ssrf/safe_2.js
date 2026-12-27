'use server';

const RECEIVERS = new Set(['hooks.slack.com', 'discord.com']);

export async function sendTestEvent(formData) {
  let endpoint;
  try {
    endpoint = new URL(String(formData.get('endpoint')));
  } catch {
    return { error: 'Invalid address' };
  }
  if (endpoint.protocol !== 'https:' || !RECEIVERS.has(endpoint.hostname)) {
    return { error: 'Unsupported receiver' };
  }
  const response = await fetch(endpoint, {
    method: 'POST',
    redirect: 'error',
    body: JSON.stringify({ text: 'ping' }),
  });
  return { status: response.status };
}

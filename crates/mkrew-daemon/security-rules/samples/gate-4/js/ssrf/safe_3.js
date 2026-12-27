'use server';

const ALLOWED_HOSTS = new Set(['hooks.slack.com', 'discord.com']);

export async function registerWebhook(formData) {
  const target = new URL(String(formData.get('callback')));
  if (target.protocol !== 'https:' || !ALLOWED_HOSTS.has(target.hostname)) {
    throw new Error('Webhook host not allowed');
  }
  const response = await fetch(target, {
    method: 'POST',
    redirect: 'error',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ text: 'Webhook connected' }),
  });
  return { delivered: response.ok };
}

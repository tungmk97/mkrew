"use server";

import axios from "axios";

const ENDPOINTS: ReadonlyMap<string, string> = new Map([
  ["slack", "https://hooks.slack.com/services/T000/B000/XXXX"],
  ["ops", "https://alerts.example.com/hooks/ops"],
]);

export async function testWebhook(formData: FormData) {
  const endpoint = ENDPOINTS.get(String(formData.get("channel")));
  if (!endpoint) {
    return { ok: false, status: 0 };
  }
  const response = await axios.post(endpoint, { event: "ping" }, { timeout: 5000, maxRedirects: 0 });
  return { ok: response.status < 300, status: response.status };
}

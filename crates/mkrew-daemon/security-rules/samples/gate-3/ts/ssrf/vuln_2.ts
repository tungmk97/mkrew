"use server";

import axios from "axios";
import { z } from "zod";

const Webhook = z.object({ endpoint: z.string().url() });

export async function testWebhook(formData: FormData) {
  const { endpoint } = Webhook.parse({ endpoint: formData.get("endpoint") });
  if (!endpoint.startsWith("http")) {
    return { ok: false, status: 0 };
  }
  const response = await axios.post(endpoint, { event: "ping" }, { timeout: 5000 });
  return { ok: response.status < 300, status: response.status };
}

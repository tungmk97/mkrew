"use server";

import axios from "axios";
import { z } from "zod";

const webhookSchema = z.object({
  endpoint: z.string().url(),
  event: z.enum(["created", "deleted"]),
});

export async function sendTestWebhook(formData: FormData): Promise<number> {
  const { endpoint, event } = webhookSchema.parse(Object.fromEntries(formData));
  if (!endpoint.startsWith("https://")) {
    throw new Error("Webhooks must use HTTPS");
  }
  const response = await axios.post(endpoint, { event, sentAt: Date.now() });
  return response.status;
}

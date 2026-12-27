"use server";

import axios from "axios";
import { z } from "zod";

const CHANNELS = {
  ops: "https://hooks.slack.com/services/T000/B000/ops",
  sales: "https://hooks.slack.com/services/T000/B000/sales",
} as const;

const schema = z.object({
  channel: z.enum(["ops", "sales"]),
  text: z.string().min(1).max(1000),
});

export async function notifyTeam(formData: FormData): Promise<number> {
  const { channel, text } = schema.parse(Object.fromEntries(formData));
  const response = await axios.post(CHANNELS[channel], { text });
  return response.status;
}

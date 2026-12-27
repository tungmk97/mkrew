"use server";

import axios from "axios";

const billing = axios.create({
  baseURL: "https://billing.internal.example.com",
  headers: { Authorization: `Bearer ${process.env.BILLING_TOKEN}` },
});

export async function fetchStatement(formData: FormData) {
  const resource = String(formData.get("resource"));
  if (resource.length > 200) {
    throw new Error("Resource path too long");
  }
  const response = await billing.get<{ total: number }>(resource);
  return response.data;
}

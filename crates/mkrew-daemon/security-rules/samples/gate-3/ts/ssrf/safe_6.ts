"use server";

import axios from "axios";
import { z } from "zod";

const billing = axios.create({
  baseURL: "https://billing.internal.example.com",
  headers: { Authorization: `Bearer ${process.env.BILLING_TOKEN}` },
  maxRedirects: 0,
});

const StatementId = z.coerce.number().int().positive();

export async function fetchStatement(formData: FormData) {
  const id = StatementId.parse(formData.get("statementId"));
  const response = await billing.get<{ total: number }>(`/statements/${id}`);
  return response.data;
}

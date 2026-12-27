import axios from "axios";
import { NextRequest, NextResponse } from "next/server";

const billing = axios.create({ baseURL: "https://billing.example.com/api", timeout: 5000 });

export async function GET(request: NextRequest) {
  const invoiceId = Number(request.nextUrl.searchParams.get("invoice"));
  if (!Number.isSafeInteger(invoiceId) || invoiceId <= 0) {
    return NextResponse.json({ error: "invalid invoice" }, { status: 400 });
  }
  const { data } = await billing.get(`/invoices/${invoiceId}`);
  return NextResponse.json(data);
}

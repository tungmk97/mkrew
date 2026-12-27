import axios, { AxiosInstance } from "axios";
import { NextRequest, NextResponse } from "next/server";

class CrmClient {
  private readonly http: AxiosInstance = axios.create({
    baseURL: "https://crm.internal.example.com/api",
    timeout: 5000,
  });

  async fetchResource(resource: string) {
    const { data } = await this.http.get(resource);
    return data;
  }
}

const crm = new CrmClient();

export async function GET(request: NextRequest) {
  const resource = request.nextUrl.searchParams.get("resource") ?? "contacts";
  return NextResponse.json(await crm.fetchResource(resource));
}

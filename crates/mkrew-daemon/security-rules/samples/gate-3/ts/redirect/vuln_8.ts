import { Controller, Get, Query, Redirect } from "@nestjs/common";

@Controller("billing")
export class BillingController {
  @Get("return")
  @Redirect()
  finish(@Query("status") status: string, @Query("returnUrl") returnUrl: string) {
    if (status !== "paid") {
      return { url: "/billing/failed" };
    }
    return { url: returnUrl || "/billing/thanks" };
  }
}

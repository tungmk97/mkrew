import { Controller, Get, Param, ParseIntPipe, Redirect } from "@nestjs/common";

@Controller("billing")
export class BillingController {
  @Get("return/:invoiceId")
  @Redirect()
  finish(@Param("invoiceId", ParseIntPipe) invoiceId: number) {
    return { url: `/billing/invoices/${invoiceId}` };
  }
}

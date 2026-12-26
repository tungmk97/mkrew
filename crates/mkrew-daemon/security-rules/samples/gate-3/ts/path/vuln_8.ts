import { Controller, Get, Param, Res, BadRequestException } from "@nestjs/common";
import { Response } from "express";
import { join } from "path";

@Controller("invoices")
export class InvoiceFilesController {
  private readonly root = join(process.cwd(), "invoices");

  @Get(":customer/:file")
  download(
    @Param("customer") customer: string,
    @Param("file") file: string,
    @Res() res: Response,
  ) {
    if (!/^[a-z0-9-]+$/.test(customer)) {
      throw new BadRequestException("bad customer");
    }
    res.sendFile(join(this.root, customer, file));
  }
}

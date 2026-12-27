import { Controller, Get, NotFoundException, Param, ParseIntPipe, StreamableFile } from "@nestjs/common";
import { createReadStream, existsSync } from "fs";
import { join } from "path";

@Controller("invoices")
export class InvoiceFilesController {
  private readonly root = join(process.cwd(), "invoices");

  @Get(":id")
  download(@Param("id", ParseIntPipe) id: number): StreamableFile {
    const file = join(this.root, `invoice-${id}.pdf`);
    if (!existsSync(file)) {
      throw new NotFoundException();
    }
    return new StreamableFile(createReadStream(file), { type: "application/pdf" });
  }
}

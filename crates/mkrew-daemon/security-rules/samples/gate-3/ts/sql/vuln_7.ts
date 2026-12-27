import { Controller, Get, Query } from "@nestjs/common";
import { InjectDataSource } from "@nestjs/typeorm";
import { DataSource } from "typeorm";

@Controller("audit")
export class AuditController {
  constructor(@InjectDataSource() private readonly dataSource: DataSource) {}

  @Get()
  list(@Query("actor") actor: string, @Query("limit") limit = "20") {
    if (Number.isNaN(Number(limit))) {
      return [];
    }
    return this.dataSource.query(
      `SELECT * FROM audit_log WHERE actor = '${actor}' ORDER BY created_at DESC LIMIT ${Number(limit)}`,
    );
  }
}

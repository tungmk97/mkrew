import { HttpService } from "@nestjs/axios";
import { Controller, Get, Param, ParseUUIDPipe } from "@nestjs/common";
import { firstValueFrom } from "rxjs";

@Controller("shipments")
export class ShipmentsController {
  constructor(private readonly http: HttpService) {}

  @Get(":id")
  async track(@Param("id", ParseUUIDPipe) id: string) {
    const { data } = await firstValueFrom(
      this.http.get(`https://carrier.example.com/track/${id}`),
    );
    return data;
  }
}

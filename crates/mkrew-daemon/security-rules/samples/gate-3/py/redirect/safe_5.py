from fastapi import FastAPI, Request
from fastapi.responses import RedirectResponse

app = FastAPI()


@app.get("/products/{product_id}", name="product_detail")
def product_detail(product_id: int):
    return {"id": product_id}


@app.post("/cart/add/{sku}")
def add_to_cart(sku: int, request: Request):
    destination = request.url_for("product_detail", product_id=sku)
    return RedirectResponse(destination, status_code=303)

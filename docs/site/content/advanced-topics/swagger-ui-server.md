---
title: "Viewing a Spec in Swagger UI"
weight: 3
---

# Operations: Viewing a Spec in Swagger UI

Swagger UI turns an OpenAPI specification into an interactive site. You can read about every endpoint, parameter and model there, and send requests.

> `firestone generate openapi --ui-server` is gone since version 0.12. Swagger UI's own image does the same.

## Start Swagger UI

1.  **Generate the spec**:

    ```bash
    firestone generate \
        --title "My API" \
        --description "An API" \
        --version 1.0 \
        --resources ./user.yaml \
        openapi > openapi.yaml
    ```

2.  **Serve it**:

    ```bash
    docker run --rm -p 8080:8080 \
        -e SWAGGER_JSON=/spec/openapi.yaml \
        -v "$PWD:/spec" \
        swaggerapi/swagger-ui
    ```

3.  **Open** http://localhost:8080

After a change to a resource, generate the spec again and reload the page.

## Interacting with Your API

Once the Swagger UI is running, you can explore and test your API.

-   **Endpoints**: Each API path (e.g., `/users` and `/users/{user_id}`) is listed. Click on an endpoint to expand its available methods.
-   **"Try it out"**: For any operation, click the "Try it out" button. This will make the parameter fields editable.
-   **Parameters**: Fill in any required parameters, such as an ID for a `GET /users/{user_id}` request or a JSON body for a `POST /users` request.
-   **Execute**: Click the "Execute" button to make a live API call.

**Note**: The "Execute" button makes a real HTTP request from your browser to the server URL defined in the OpenAPI specification (by default, `/`). This will likely result in a "network error" because your actual backend API is not running at that address. Swagger UI *visualizes* the API contract; it does not mock the API's implementation. To handle the requests, you would need to run a separate backend server (like one generated with `firestone generate server`) that implements the API.

## Authenticating in Swagger UI

If you have defined security schemes in your resource schema, an "Authorize" button will appear at the top right of the Swagger UI page.

1.  **Click "Authorize"**: A dialog box will appear with fields for each security scheme you've defined.
2.  **Enter Credentials**: For a `bearerAuth` scheme, you would paste your JWT into the value field. For an `apiKeyAuth`, you would enter your API key.
3.  **Authorize**: Click the "Authorize" button in the dialog.

Once authorized, every request you make by clicking "Execute" will automatically include the necessary `Authorization` header or API key. This is an excellent way to test protected endpoints.

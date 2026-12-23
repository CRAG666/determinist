defmodule Library.Api do
  use Plug.Router

  alias Library.Store

  plug(:match)
  plug(Plug.Parsers, parsers: [:json], json_decoder: JSON)
  plug(:dispatch)

  get "/books" do
    json(conn, 200, Store.available())
  end

  post "/books" do
    case conn.body_params do
      %{"isbn" => isbn, "copies" => copies}
      when is_binary(isbn) and is_integer(copies) and copies > 0 ->
        Store.apply(&{:ok, Library.add_book(&1, isbn, copies)})
        json(conn, 201, %{})

      _ ->
        json(conn, 400, %{error: :bad_request})
    end
  end

  post "/loans" do
    case conn.body_params do
      %{"member" => member, "isbn" => isbn} when is_binary(member) and is_binary(isbn) ->
        respond(conn, 201, Store.apply(&Library.loan(&1, member, isbn)))

      _ ->
        json(conn, 400, %{error: :bad_request})
    end
  end

  delete "/loans/:member/:isbn" do
    respond(conn, 204, Store.apply(&Library.give_back(&1, member, isbn)))
  end

  match _ do
    json(conn, 404, %{error: :not_found})
  end

  defp respond(conn, 204, :ok), do: send_resp(conn, 204, "")
  defp respond(conn, status, :ok), do: json(conn, status, %{})
  defp respond(conn, _status, {:error, reason}), do: json(conn, 409, %{error: reason})

  defp json(conn, status, payload) do
    conn
    |> put_resp_content_type("application/json")
    |> send_resp(status, JSON.encode!(payload))
  end
end

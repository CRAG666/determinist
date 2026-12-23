defmodule Library.ApiTest do
  use ExUnit.Case
  import Plug.Test
  import Plug.Conn

  setup do
    Library.Store.reset()
  end

  defp call(method, path, body \\ nil) do
    conn =
      method
      |> conn(path, body && JSON.encode!(body))
      |> put_req_header("content-type", "application/json")
      |> Library.Api.call(Library.Api.init([]))

    {conn.status, if(conn.resp_body == "", do: nil, else: JSON.decode!(conn.resp_body))}
  end

  test "loan and return update availability" do
    assert {201, _} = call(:post, "/books", %{isbn: "b1", copies: 1})
    assert {201, _} = call(:post, "/loans", %{member: "m1", isbn: "b1"})
    assert call(:get, "/books") == {200, %{"b1" => 0}}
    assert call(:delete, "/loans/m1/b1") == {204, nil}
    assert call(:get, "/books") == {200, %{"b1" => 1}}
  end

  test "rejected loan is a conflict" do
    call(:post, "/books", %{isbn: "b1", copies: 1})
    call(:post, "/loans", %{member: "m1", isbn: "b1"})
    assert call(:post, "/loans", %{member: "m2", isbn: "b1"}) == {409, %{"error" => "no_copies"}}
  end

  test "invalid payload is a bad request" do
    bad_request = {400, %{"error" => "bad_request"}}
    assert call(:post, "/books", %{isbn: "b1"}) == bad_request
    assert call(:post, "/books", %{isbn: "b1", copies: 0}) == bad_request
    assert call(:post, "/books", %{isbn: 1, copies: 1}) == bad_request
    assert call(:post, "/loans", %{member: 1, isbn: "b1"}) == bad_request
    assert call(:post, "/loans", %{member: "m1", isbn: 1}) == bad_request
  end

  test "unknown route" do
    assert call(:get, "/nothing") == {404, %{"error" => "not_found"}}
  end

  test "responses are json" do
    conn = Library.Api.call(conn(:get, "/books"), Library.Api.init([]))
    assert get_resp_header(conn, "content-type") == ["application/json; charset=utf-8"]
  end
end

defmodule LibraryTest do
  use ExUnit.Case, async: true

  # Same constants as spec/Library.cfg; TLC reports this many distinct states.
  @books ~w(b1 b2 b3)
  @members ~w(m1 m2 m3)
  @copies 2
  @spec_distinct_states 265

  defp stocked, do: Enum.reduce(@books, %Library{}, &Library.add_book(&2, &1, @copies))

  defp loan!(library, member, isbn) do
    {:ok, updated} = Library.loan(library, member, isbn)
    updated
  end

  defp reachable_states(frontier, seen) do
    following =
      for state <- frontier,
          action <- [&Library.loan/3, &Library.give_back/3],
          member <- @members,
          isbn <- @books,
          {:ok, next} <- [action.(state, member, isbn)],
          not is_map_key(seen, next.loans),
          into: %{},
          do: {next.loans, next}

    if following == %{} do
      Map.values(seen)
    else
      reachable_states(Map.values(following), Map.merge(seen, following))
    end
  end

  setup_all do
    start = stocked()
    %{states: reachable_states([start], %{start.loans => start})}
  end

  describe "spec conformance" do
    test "reaches exactly the states of the spec", %{states: states} do
      assert length(states) == @spec_distinct_states
    end

    test "conservation", %{states: states} do
      for state <- states, isbn <- @books do
        borrowers = Enum.count(state.loans, &match?({_, ^isbn}, &1))
        assert state.available[isbn] + borrowers == @copies
      end
    end

    test "limit respected", %{states: states} do
      for state <- states, member <- @members do
        assert Enum.count(state.loans, &match?({^member, _}, &1)) <= Library.max_loans()
      end
    end
  end

  describe "rejections" do
    test "unknown book" do
      assert Library.loan(%Library{}, "m1", "b1") == {:error, :unknown_book}
    end

    test "already borrowed" do
      library = loan!(stocked(), "m1", "b1")
      assert Library.loan(library, "m1", "b1") == {:error, :already_borrowed}
    end

    test "loan limit" do
      library = stocked() |> loan!("m1", "b1") |> loan!("m1", "b2")
      assert Library.loan(library, "m1", "b3") == {:error, :loan_limit}
    end

    test "no copies" do
      library = stocked() |> loan!("m1", "b1") |> loan!("m2", "b1")
      assert Library.loan(library, "m3", "b1") == {:error, :no_copies}
    end

    test "not borrowed" do
      assert Library.give_back(stocked(), "m1", "b1") == {:error, :not_borrowed}
    end
  end

  test "adding an existing book adds copies" do
    library = %Library{} |> Library.add_book("b1", 2) |> Library.add_book("b1", 3)
    assert library.available == %{"b1" => 5}
  end
end

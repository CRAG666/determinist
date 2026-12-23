defmodule Conformance do
  # Same constants as Library.cfg; action names match the spec's.
  @books ~w(b1 b2 b3)
  @members ~w(m1 m2 m3)
  @copies 2

  def run do
    start = Enum.reduce(@books, %Library{}, &Library.add_book(&2, &1, @copies))
    IO.puts(JSON.encode!(%{init: spec_state(start)}))
    explore([start], MapSet.new([start]))
  end

  defp explore([], _seen), do: :ok

  defp explore([library | rest], seen) do
    following =
      for {name, action} <- [{"Loan", &Library.loan/3}, {"Return", &Library.give_back/3}],
          member <- @members,
          isbn <- @books,
          {:ok, next} <- [action.(library, member, isbn)] do
        step = %{from: spec_state(library), action: "#{name}(#{member},#{isbn})", to: spec_state(next)}
        IO.puts(JSON.encode!(step))
        next
      end

    unseen = following |> Enum.uniq() |> Enum.reject(&MapSet.member?(seen, &1))
    explore(rest ++ unseen, Enum.into(unseen, seen))
  end

  defp spec_state(library) do
    %{
      available: %{"#map" => library.available |> Enum.sort() |> Enum.map(&Tuple.to_list/1)},
      loans: %{"#set" => library.loans |> Enum.sort() |> Enum.map(&Tuple.to_list/1)}
    }
  end
end

Conformance.run()

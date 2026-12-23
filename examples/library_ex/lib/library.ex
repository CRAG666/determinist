defmodule Library do
  @max_loans 2

  defstruct available: %{}, loans: MapSet.new()

  def max_loans, do: @max_loans

  def add_book(%Library{} = library, isbn, copies) do
    %{library | available: Map.update(library.available, isbn, copies, &(&1 + copies))}
  end

  def loan(%Library{} = library, member, isbn) do
    cond do
      not is_map_key(library.available, isbn) -> {:error, :unknown_book}
      MapSet.member?(library.loans, {member, isbn}) -> {:error, :already_borrowed}
      Enum.count(library.loans, &match?({^member, _}, &1)) >= @max_loans -> {:error, :loan_limit}
      library.available[isbn] == 0 -> {:error, :no_copies}
      true -> {:ok, move(library, member, isbn, -1, &MapSet.put/2)}
    end
  end

  def give_back(%Library{} = library, member, isbn) do
    if MapSet.member?(library.loans, {member, isbn}) do
      {:ok, move(library, member, isbn, 1, &MapSet.delete/2)}
    else
      {:error, :not_borrowed}
    end
  end

  defp move(library, member, isbn, copies, update_loans) do
    %{
      library
      | available: Map.update!(library.available, isbn, &(&1 + copies)),
        loans: update_loans.(library.loans, {member, isbn})
    }
  end
end

using System.Globalization;
using System.Text.Json;
using System.Text.RegularExpressions;

namespace NetFxDbg.Engine;

public sealed class ExpressionEvaluator(VariableInspector inspector)
{
    public InspectedVariable Evaluate(string expression, IReadOnlyList<InspectedVariable> locals)
    {
        var comparison = Regex.Match(expression, "^(.+?)\\s*(==|!=|>=|<=|>|<)\\s*(.+)$");
        if (comparison.Success)
        {
            var left = Operand(comparison.Groups[1].Value, locals);
            var right = Operand(comparison.Groups[3].Value, locals);
            var op = comparison.Groups[2].Value;
            int compared;
            if (left.Raw is IConvertible && right.Raw is IConvertible && left.Raw is not string && right.Raw is not string && left.Raw is not bool && right.Raw is not bool)
                compared = Convert.ToDouble(left.Raw, CultureInfo.InvariantCulture).CompareTo(Convert.ToDouble(right.Raw, CultureInfo.InvariantCulture));
            else compared = string.Compare(left.value, right.value, StringComparison.Ordinal);
            var result = op switch { "==" => compared == 0, "!=" => compared != 0, ">=" => compared >= 0, "<=" => compared <= 0, ">" => compared > 0, _ => compared < 0 };
            return new(expression, result ? "true" : "false", "bool", 0, result);
        }
        return Operand(expression, locals);
    }
    private InspectedVariable Operand(string expression, IReadOnlyList<InspectedVariable> locals)
    {
        expression = expression.Trim();
        if (expression == "null") return new(expression, "null", "null", 0);
        if (expression is "true" or "false") return new(expression, expression, "bool", 0, expression == "true");
        if (double.TryParse(expression, NumberStyles.Float, CultureInfo.InvariantCulture, out var numeric)) return new(expression, expression, "number", 0, numeric);
        if (expression.StartsWith('"') && expression.EndsWith('"')) return new(expression, expression, "string", 0, JsonSerializer.Deserialize<string>(expression));
        var match = Regex.Match(expression, "^[A-Za-z_][A-Za-z0-9_]*(?:(?:\\.[A-Za-z_][A-Za-z0-9_]*)|(?:\\[\\d+\\]))*$");
        if (!match.Success) throw new ArgumentException("Supported expressions: identifiers, members, array indexes and simple comparisons.");
        var parts = Regex.Matches(expression, "[A-Za-z_][A-Za-z0-9_]*|\\[\\d+\\]").Select(part => part.Value).ToArray();
        var current = locals.FirstOrDefault(item => item.name == parts[0]) ?? throw new ArgumentException($"Unknown identifier: {parts[0]}");
        foreach (var part in parts.Skip(1))
            current = inspector.Get(current.variablesReference).FirstOrDefault(item => item.name == part) ?? throw new ArgumentException($"Member unavailable: {part}");
        if (current.value == "<unavailable>") throw new InvalidOperationException("Value unavailable at this instruction.");
        return current;
    }
}

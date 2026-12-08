using System.Globalization;
using System.Text.Json;
using System.Text.RegularExpressions;
using ClrDebug;

namespace NetFxDbg.Engine;

public sealed class ExpressionEvaluator(VariableInspector inspector)
{
    public InspectedVariable Evaluate(string expression, IReadOnlyList<InspectedVariable> locals, bool allowEvaluation = true) =>
        Evaluate(expression, () => locals, allowEvaluation);
    public InspectedVariable Evaluate(string expression, Func<IReadOnlyList<InspectedVariable>> locals, bool allowEvaluation = true) =>
        new Parser(inspector, expression, locals, allowEvaluation).Parse();

    private sealed class Parser(VariableInspector inspector, string expression, Func<IReadOnlyList<InspectedVariable>> locals, bool allowEvaluation)
    {
        private readonly List<string> _tokens = Tokenize(expression);
        private int _position, _depth;
        private string Current => _position < _tokens.Count ? _tokens[_position] : "";
        private static readonly string[][] Operators = [["??"], ["||"], ["&&"], ["==", "!="], ["<", "<=", ">", ">="], ["+", "-"], ["*", "/", "%"]];
        private static InspectedVariable Null => new("", "null", "null", 0);
        private static List<string> Tokenize(string text)
        {
            if (text.Length > 8192) throw new ArgumentException("Expression is too long.");
            var result = new List<string>();
            var pattern = new Regex("\\G\\s*(\"(?:\\\\.|[^\"\\\\])*\"|'(?:\\\\.|[^'\\\\])'|(?:\\d+(?:\\.\\d*)?|\\.\\d+)(?:[eE][+-]?\\d+)?|[A-Za-z_][A-Za-z_0-9]*|\\?\\.|\\?\\?|==|!=|<=|>=|&&|\\|\\||[.()\\[\\]+*/%!<>-])", RegexOptions.CultureInvariant);
            var offset = 0;
            while (offset < text.Length && !string.IsNullOrWhiteSpace(text[offset..]))
            {
                var match = pattern.Match(text, offset);
                if (!match.Success) throw new ArgumentException($"Unsupported token at position {offset}.");
                result.Add(match.Groups[1].Value); offset += match.Length;
                if (result.Count > 1024) throw new ArgumentException("Expression token limit exceeded.");
            }
            return result;
        }
        public InspectedVariable Parse()
        {
            var value = Binary(0, true);
            if (Current != "") throw new ArgumentException($"Unexpected token: {Current}");
            return value with { name = expression };
        }
        private bool Take(string token)
        {
            if (Current != token) return false;
            _position++; return true;
        }
        private void Expect(string token)
        {
            if (!Take(token)) throw new ArgumentException($"Expected {token}.");
        }
        private InspectedVariable Binary(int precedence, bool execute)
        {
            if (precedence == Operators.Length) return Unary(execute);
            var left = Binary(precedence + 1, execute);
            while (Operators[precedence].Contains(Current))
            {
                var operation = _tokens[_position++];
                var evaluateRight = execute && (operation switch { "&&" => Boolean(left), "||" => !Boolean(left), "??" => left.type == "null", _ => true });
                var right = Binary(operation == "??" ? precedence : precedence + 1, evaluateRight);
                if (!execute) continue;
                left = operation switch
                {
                    "&&" => Value(Boolean(left) && Boolean(right)),
                    "||" => Value(Boolean(left) || Boolean(right)),
                    "??" => left.type == "null" ? right : left,
                    _ => Apply(operation, left, right)
                };
            }
            return left;
        }
        private InspectedVariable Unary(bool execute)
        {
            if (++_depth > 128) throw new ArgumentException("Expression nesting limit exceeded.");
            try
            {
                if (Take("!")) { var operand = Unary(execute); return execute ? Value(!Boolean(operand)) : Null; }
                if (Take("-")) { var operand = Unary(execute); return execute ? UnaryNumber(operand, true) : Null; }
                if (Take("+")) { var operand = Unary(execute); return execute ? UnaryNumber(operand, false) : Null; }
                InspectedVariable current;
                if (Take("(")) { current = Binary(0, execute); Expect(")"); }
                else
                {
                    var token = Current;
                    if (token is "" or "." || !Regex.IsMatch(token, "^[A-Za-z_0-9\"'.]")) throw new ArgumentException("Expected an expression.");
                    _position++;
                    if (!execute) current = Null;
                    else if (token == "null") current = Null;
                    else if (token is "true" or "false") current = Value(token == "true");
                    else if (token.StartsWith('"')) current = Value(JsonSerializer.Deserialize<string>(token)!);
                    else if (token.StartsWith('\'')) current = Value(token.Length == 3 ? token[1] : token[2] switch { 'n' => '\n', 'r' => '\r', 't' => '\t', '\\' => '\\', '\'' => '\'', _ => throw new ArgumentException("Unsupported character escape.") });
                    else if (int.TryParse(token, NumberStyles.None, CultureInfo.InvariantCulture, out var integer)) current = VariableInspector.Number(integer);
                    else if (long.TryParse(token, NumberStyles.None, CultureInfo.InvariantCulture, out var longInteger)) current = Value(longInteger);
                    else if (double.TryParse(token, NumberStyles.Float, CultureInfo.InvariantCulture, out var number)) current = Value(number);
                    else current = locals().FirstOrDefault(item => item.name == token) ?? throw new ArgumentException($"Unknown identifier: {token}");
                }
                var nullChain = false;
                while (Current is "." or "?." or "[")
                {
                    if (Take("["))
                    {
                        var index = Binary(0, execute && !nullChain); Expect("]");
                        if (execute && !nullChain) current = inspector.Index(current, index, allowEvaluation);
                    }
                    else
                    {
                        var optional = Take("?.");
                        if (!optional) Expect(".");
                        var member = Current;
                        if (!Regex.IsMatch(member, "^[A-Za-z_][A-Za-z_0-9]*$")) throw new ArgumentException("Expected a member name.");
                        _position++;
                        nullChain |= execute && optional && current.type == "null";
                        if (Take("("))
                        {
                            Expect(")");
                            if (member != "ToString") throw new ArgumentException("Only ToString() method calls are supported.");
                            if (execute && !nullChain)
                            {
                                if (!allowEvaluation) throw new InvalidOperationException("Method calls are disabled for hover evaluation.");
                                current = current.Target == null && current.Raw != null ? Value(Convert.ToString(current.Raw, CultureInfo.InvariantCulture)!)
                                    : inspector.Invoke?.Invoke(current, member, []) ?? throw new InvalidOperationException("Function evaluation is unavailable.");
                            }
                        }
                        else if (execute && !nullChain) current = inspector.Member(current, member, allowEvaluation);
                    }
                }
                if (current.value == "<unavailable>" && execute) throw new InvalidOperationException("Value unavailable at this instruction.");
                return nullChain ? Null : current;
            }
            finally { _depth--; }
        }
        private static bool Boolean(InspectedVariable value) => value.Raw is bool flag ? flag : throw new ArgumentException("A boolean operand is required.");
        private static object Numeric(InspectedVariable value) => value.Raw is sbyte or byte or short or ushort or int or uint or long or ulong or char or float or double or decimal
            ? value.Raw : throw new ArgumentException("A numeric operand is required.");
        private static InspectedVariable UnaryNumber(InspectedVariable operand, bool negate)
        {
            dynamic number = Numeric(operand);
            return Value(negate ? -number : +number);
        }
        private static InspectedVariable Value(object value)
        {
            return value switch
            {
                bool flag => new("", flag ? "true" : "false", "bool", 0, flag),
                string text => new("", JsonSerializer.Serialize(text), "string", 0, text),
                char character => new("", $"'{character}'", "char", 0, character),
                _ => new("", Convert.ToString(value, CultureInfo.InvariantCulture)!, value switch { int => "int", uint => "uint", long => "long", ulong => "ulong", float => "float", decimal => "decimal", _ => "double" }, 0, value)
            };
        }
        private static InspectedVariable Apply(string operation, InspectedVariable left, InspectedVariable right)
        {
            if (operation is "==" or "!=")
            {
                bool equal;
                if (left.type == "null" || right.type == "null") equal = left.type == right.type;
                else if (left.Raw is IConvertible && right.Raw is IConvertible && left.Raw is not (string or bool) && right.Raw is not (string or bool)) equal = (dynamic)Numeric(left) == (dynamic)Numeric(right);
                else if (left.Target != null && right.Target != null) equal = ReferenceAddress(left) == ReferenceAddress(right);
                else equal = Equals(left.Raw, right.Raw);
                return Value(operation == "==" ? equal : !equal);
            }
            if (operation == "+" && (left.Raw is string || right.Raw is string)) return Value(Convert.ToString(left.Raw, CultureInfo.InvariantCulture) + Convert.ToString(right.Raw, CultureInfo.InvariantCulture));
            dynamic leftNumber = Numeric(left); dynamic rightNumber = Numeric(right);
            if (operation is "<" or "<=" or ">" or ">=") return Value(operation switch { "<" => leftNumber < rightNumber, "<=" => leftNumber <= rightNumber, ">" => leftNumber > rightNumber, _ => leftNumber >= rightNumber });
            var result = operation switch { "+" => leftNumber + rightNumber, "-" => leftNumber - rightNumber, "*" => leftNumber * rightNumber, "/" => leftNumber / rightNumber, "%" => leftNumber % rightNumber, _ => throw new ArgumentException("Unsupported operator.") };
            return Value(result);
        }
        private static long ReferenceAddress(InspectedVariable value) => value.Target!.As<ClrDebug.CorDebugReferenceValue>().Value;
    }
}

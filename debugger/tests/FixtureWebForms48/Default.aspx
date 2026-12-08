<%@ Page Language="C#" AutoEventWireup="true" CodeBehind="Default.aspx.cs" Inherits="FixtureWebForms.DefaultPage" %>
<!DOCTYPE html><html><head><title>netfxdbg fixture</title></head><body><form runat="server"><asp:Literal ID="Result" runat="server" /><% string inlineTag = "InlineAspx:" + 99;
Response.Write(inlineTag); // BP_ASPX_INLINE
%></form></body></html>

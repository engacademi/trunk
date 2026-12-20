`timescale 1ns/1ps
module counter_tb;
  reg clock = 0;
  reg [3:0] count = 0;
  always #5 clock = ~clock;
  always @(posedge clock) count <= count + 1'b1;
  initial begin
    #42;
    if (count !== 4'd4)
      $display("COUNTER FAIL: observed %d", count);
    else
      $display("COUNTER PASS: observed %d", count);
    $finish;
  end
endmodule
